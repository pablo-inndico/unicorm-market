//! What the decision path leaves for the status file, without waiting.
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use v2_entry_flow::{FlowRecord, PathOutcome, Source, Verdict};

#[path = "run_manifest.rs"]
mod run_manifest;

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
        Source::Rebound => "rebound",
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
        Verdict::NetTargetTooSmall => "net_target_too_small",
        Verdict::Unplanned => "unplanned",
        Verdict::Observed => "observed",
        Verdict::NoAdvantage => "no_advantage",
        Verdict::Busy => "busy",
        Verdict::Vetoed(_) => "vetoed",
        Verdict::Opened => "opened",
        Verdict::Resting => "resting",
        Verdict::NotFilled => "not_filled",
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
            FlowRecord::Followed(_) | FlowRecord::Supervised(_) | FlowRecord::Exposure(_) => {}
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
    pub(crate) scope: Option<std::sync::Arc<str>>,
    pub(crate) shadow_scope: Option<std::sync::Arc<str>>,
    pub(crate) authority: usize,
    pub(crate) book_observable: bool,
    pub(crate) book_age_us: Option<u64>,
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
    run_manifest: Option<run_manifest::RunManifest>,
    first_event_us: AtomicU64,
    last_event_us: AtomicU64,
    call: AtomicUsize,
    scope: Mutex<Option<std::sync::Arc<str>>>,
    shadow_scope: std::sync::OnceLock<std::sync::Arc<str>>,
    authority: AtomicUsize,
    book_observable: AtomicBool,
    // Store age + 1 so an unseen book is distinguishable from a new quote.
    book_age: AtomicU64,
    open_position: AtomicBool,
    live: Mutex<Option<LiveView>>,
    flow: Mutex<FlowTotals>,
    uncounted: AtomicU64,
}

impl StatusTally {
    /// Called at setup, before either writer can create or migrate a run file.
    pub(crate) fn for_run(
        settings: &v2_operation_settings::OperationSnapshot,
        status: Option<&std::path::Path>,
        direction: Option<&std::path::Path>,
        shadow: Option<&std::path::Path>,
    ) -> Self {
        Self {
            run_manifest: run_manifest::RunManifest::prepare(settings, status, direction, shadow),
            ..Self::default()
        }
    }

    pub(crate) fn publish_run_manifest(&self, scope: Option<&str>) -> std::io::Result<()> {
        if let Some(manifest) = &self.run_manifest {
            manifest.publish(scope)?;
        }
        Ok(())
    }

    /// A run file has one Shadow identity while measurement can switch instruments.
    pub(crate) fn set_shadow_scope(&self, key: &std::sync::Arc<str>) {
        let _ = self.shadow_scope.set(key.clone());
    }

    pub(crate) fn set_scope(&self, scope: &std::sync::Arc<str>) -> bool {
        if let Some(manifest) = &self.run_manifest {
            manifest.bind(scope);
        }
        let Ok(mut current) = self.scope.try_lock() else {
            return false;
        };
        if current.as_deref() != Some(scope) {
            let Ok(mut live) = self.live.try_lock() else {
                return false;
            };
            *live = None;
            self.book_age.store(0, Ordering::Relaxed);
            self.book_observable.store(false, Ordering::Relaxed);
            self.first_event_us.store(0, Ordering::Relaxed);
            self.last_event_us.store(0, Ordering::Relaxed);
            self.call.store(0, Ordering::Relaxed);
            *current = Some(scope.clone());
        }
        true
    }

    /// Receive-clock age of canonical depth, including periods without market events.
    pub(crate) fn observation(&self, observable: bool, age_us: u64) {
        self.book_observable.store(observable, Ordering::Relaxed);
        self.book_age
            .store(age_us.saturating_add(1), Ordering::Release);
    }

    pub(crate) fn authority(&self, value: usize) {
        self.authority.store(value, Ordering::Release);
    }
    /// One accepted event at `exchange_us`.
    pub(crate) fn event(&self, exchange_us: u64) {
        self.event_since(exchange_us, exchange_us);
    }

    /// One accepted event at `exchange_us` of a state whose history
    /// starts at `first_us`: earlier than the event after a warm start, so
    /// the warm-up reads the history held, not the process's own.
    pub(crate) fn event_since(&self, first_us: u64, exchange_us: u64) {
        if self.first_event_us.load(Ordering::Relaxed) == 0 {
            self.first_event_us
                .store(first_us.min(exchange_us), Ordering::Relaxed);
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
        let scope = self.scope.lock().ok();
        TallyView {
            first_event_us: seen(&self.first_event_us),
            last_event_us: seen(&self.last_event_us),
            scope: scope.as_ref().and_then(|s| (**s).clone()),
            book_age_us: self.book_age.load(Ordering::Acquire).checked_sub(1),
            book_observable: self.book_observable.load(Ordering::Relaxed),
            shadow_scope: self.shadow_scope.get().cloned(),
            authority: self.authority.load(Ordering::Acquire),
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
