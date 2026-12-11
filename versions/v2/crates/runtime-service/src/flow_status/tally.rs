//! What the decision path leaves for the status file, without waiting.
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use v2_entry_flow::{FlowRecord, PathOutcome, Source, Verdict};

use super::LiveView;
use v2_runtime_core::{BasisPoints, QuoteAmount, ratio_to_bps};

/// The words a call reads as; position 0 is "no measurement yet".
const CALLS: [&str; 9] = [
    "none",
    "long",
    "short",
    "warming_up_thesis",
    "warming_up_context",
    "book_invalid",
    "no_trade",
    "move_reverts",
    "volume_too_low",
];

/// What the chain produced since the process started.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct FlowTotals {
    pub(crate) candidates: u64,
    /// Candidates by verdict word.
    pub(crate) verdicts: BTreeMap<&'static str, u64>,
    /// Vetoed candidates by each rule that blocked them.
    pub(crate) vetoes_by_rule: BTreeMap<String, u64>,
    pub(crate) closed_trades: u64,
    pub(crate) net_quote: QuoteAmount,
    pub(crate) gross_quote: QuoteAmount,
    /// Sum over the closed trades of their result on the entry notional.
    pub(crate) net_bps: BasisPoints,
    pub(crate) gross_bps: BasisPoints,
    /// Positions of a previous process that were followed again.
    pub(crate) resumed: u64,
    /// Ended paths of the taker entry and of the resting entry of every
    /// candidate, by `<source>_<end>`.
    pub(crate) taker_paths: BTreeMap<String, u64>,
    pub(crate) passive_paths: BTreeMap<String, u64>,
}

/// `<source>_<end>` of a followed path; no outcome is a resting entry
/// that was not filled.
fn path_key(source: Source, outcome: Option<PathOutcome>) -> String {
    let source = match source {
        Source::Fusion => "fusion",
        Source::Clock => "clock",
    };
    let end = match outcome {
        None => "not_filled",
        Some(PathOutcome::Target) => "target",
        Some(PathOutcome::Stop) => "stop",
        Some(PathOutcome::Timeout { .. }) => "timeout",
        Some(PathOutcome::Censored) => "censored",
    };
    format!("{source}_{end}")
}

const fn verdict_word(verdict: &Verdict) -> &'static str {
    match verdict {
        Verdict::NoBarriers => "no_barriers",
        Verdict::ZoneTooClose => "zone_too_close",
        Verdict::RewardRiskTooLow => "reward_risk_too_low",
        Verdict::Unplanned => "unplanned",
        Verdict::Observed => "observed",
        Verdict::NoAdvantage => "no_advantage",
        Verdict::Busy => "busy",
        Verdict::Vetoed(_) => "vetoed",
        Verdict::Opened => "opened",
        Verdict::Refused(_) => "refused",
    }
}

impl FlowTotals {
    fn count(&mut self, record: &FlowRecord) {
        match record {
            FlowRecord::Candidate(candidate) => {
                self.candidates += 1;
                *self
                    .verdicts
                    .entry(verdict_word(&candidate.verdict))
                    .or_default() += 1;
                if let Verdict::Vetoed(rules) = &candidate.verdict {
                    for (rule, _) in rules {
                        *self.vetoes_by_rule.entry(format!("{rule:?}")).or_default() += 1;
                    }
                }
            }
            FlowRecord::Trade(report) => {
                self.closed_trades += 1;
                self.net_quote += report.net_quote;
                self.gross_quote += report.gross_quote;
                self.net_bps += report.net_bps;
                let gross = report.gross_quote / report.entry_notional_quote;
                self.gross_bps += ratio_to_bps(gross).unwrap_or(0.0);
            }
            FlowRecord::Resumed(_) => self.resumed += 1,
            FlowRecord::Resolved(path) => {
                let key = path_key(path.source, Some(path.outcome));
                *self.taker_paths.entry(key).or_default() += 1;
            }
            FlowRecord::Passive(resting) => {
                let key = path_key(resting.order.source, resting.outcome);
                *self.passive_paths.entry(key).or_default() += 1;
            }
        }
    }
}

/// One reading of the tally.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TallyView {
    /// Exchange time of the first and of the last accepted event.
    pub(crate) first_event_us: Option<u64>,
    pub(crate) last_event_us: Option<u64>,
    pub(crate) last_call: &'static str,
    pub(crate) open_position: bool,
    /// The picture of the latest measurement.
    pub(crate) live: Option<LiveView>,
    pub(crate) flow: FlowTotals,
    /// Records the tally could not count because it was being read.
    pub(crate) uncounted: u64,
}

/// Written by the evidence worker, read by the status writer.
#[derive(Default)]
pub(crate) struct StatusTally {
    first_event_us: AtomicU64,
    last_event_us: AtomicU64,
    call: AtomicUsize,
    open_position: AtomicBool,
    live: Mutex<Option<LiveView>>,
    flow: Mutex<FlowTotals>,
    uncounted: AtomicU64,
}

impl StatusTally {
    /// One accepted event at `exchange_us`.
    pub(crate) fn event(&self, exchange_us: u64) {
        if self.first_event_us.load(Ordering::Relaxed) == 0 {
            self.first_event_us.store(exchange_us, Ordering::Relaxed);
        }
        self.last_event_us.store(exchange_us, Ordering::Relaxed);
    }

    /// The call of the latest measurement, as `Call::word` gives it.
    pub(crate) fn call(&self, word: &'static str) {
        let code = CALLS.iter().position(|known| *known == word);
        self.call.store(code.unwrap_or(0), Ordering::Relaxed);
    }

    /// The picture of the latest measurement. Never waits: a tally that
    /// is being read keeps the previous picture.
    pub(crate) fn live(&self, view: LiveView) {
        if let Ok(mut latest) = self.live.try_lock() {
            let last_reason = latest.take().and_then(|before| before.no_trade);
            *latest = Some(LiveView {
                no_trade: view.no_trade.clone().or(last_reason),
                ..view
            });
        }
    }

    /// One record of the chain. Never waits: a tally that is being read
    /// counts the record as uncounted instead.
    pub(crate) fn record(&self, record: &FlowRecord) {
        match self.flow.try_lock() {
            Ok(mut totals) => totals.count(record),
            Err(_) => {
                self.uncounted.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    pub(crate) fn position(&self, open: bool) {
        self.open_position.store(open, Ordering::Relaxed);
    }

    pub(crate) fn read(&self) -> TallyView {
        let seen = |counter: &AtomicU64| Some(counter.load(Ordering::Relaxed)).filter(|at| *at > 0);
        TallyView {
            first_event_us: seen(&self.first_event_us),
            last_event_us: seen(&self.last_event_us),
            last_call: CALLS[self.call.load(Ordering::Relaxed).min(CALLS.len() - 1)],
            open_position: self.open_position.load(Ordering::Relaxed),
            live: self.live.lock().ok().and_then(|latest| latest.clone()),
            flow: self
                .flow
                .lock()
                .map_or_else(|_| FlowTotals::default(), |totals| totals.clone()),
            uncounted: self.uncounted.load(Ordering::Relaxed),
        }
    }

    /// Holds the tally as a reader would, for a test of contention.
    #[cfg(test)]
    pub(crate) fn held(&self) -> std::sync::MutexGuard<'_, FlowTotals> {
        self.flow.lock().unwrap()
    }
}

#[cfg(test)]
#[path = "tally_spec.rs"]
mod spec;
