//! The chain: one decision instant in, candidates, verdicts and trades out.
use v2_entry_signals::{Direction, VirtualPath, control_side};
use v2_execution_economics::{BookDepthImpact, BookLevel, compute_figures, sweep_impact};
use v2_execution_port::{Answer, ExecutionPort, Offer, ShadowExecution};
use v2_operation_settings::{DirectionMode, ExecutionChoice, SharedOperationSnapshot};
use v2_risk_contracts::{DepthImpact, TradeSide};
use v2_risk_simulation::{EntryPolicy, EntryView, OpenState, Tick};
use v2_runtime_core::{BasisPoints, MICROS_PER_SECOND, UnixMicros};

use crate::record::{Book, Candidate, FlowRecord, Instant, Verdict};
use crate::terms::Placement;
use crate::{
    EmpiricalUtility, History, LedgerStart, MidWindow, Source, assess, control_advantage,
    entry_policy, place, plan_terms, session,
};

/// Why the chain did not start.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StartError {
    /// `execution.mode = real`: readable, never runnable.
    RealExecutionDisabled,
    /// The persisted position could not be resumed.
    NotRecovered,
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::RealExecutionDisabled => "real execution disabled",
            Self::NotRecovered => "the persisted position could not be resumed",
        })
    }
}

/// The simulation chain over an execution port.
pub struct EntryFlow<P> {
    settings: SharedOperationSnapshot,
    policy: EntryPolicy,
    port: P,
    history: History,
    mids: MidWindow,
    /// Last fusion candidate per side, up then down.
    last_fusion_us: [Option<UnixMicros>; 2],
    last_clock_period: Option<u64>,
}

/// The chain over the shadow port, continuing `resumed` when a previous
/// process left a position open. `None` unless `direction.mode = measure`
/// and `execution.mode = shadow`; `real` is refused. The limit ledger
/// starts as `ledger` says: replayed, or blocking when it was rejected.
pub fn start(
    settings: SharedOperationSnapshot,
    now_us: UnixMicros,
    resumed: Option<&OpenState>,
    ledger: &LedgerStart,
) -> Result<Option<EntryFlow<ShadowExecution>>, StartError> {
    match settings.execution.mode {
        ExecutionChoice::Real => return Err(StartError::RealExecutionDisabled),
        ExecutionChoice::Off => return Ok(None),
        ExecutionChoice::Shadow => {}
    }
    if settings.direction.host.mode != DirectionMode::Measure {
        return Ok(None);
    }
    let session = session(&settings, now_us, ledger);
    let port = match resumed {
        Some(state) => {
            ShadowExecution::resume(session, NAME, state).map_err(|_| StartError::NotRecovered)?
        }
        None => ShadowExecution::new(session),
    };
    Ok(Some(EntryFlow::over(settings, port)))
}

const NAME: &str = "fusion";

const fn trade_side(direction: Direction) -> TradeSide {
    match direction {
        Direction::Up => TradeSide::Long,
        Direction::Down => TradeSide::Short,
    }
}

/// The levels a position of `side` is closed against.
fn exit_side<'a>(book: &Book<'a>, side: TradeSide) -> &'a [BookLevel] {
    match side {
        TradeSide::Long => book.bids,
        TradeSide::Short => book.asks,
    }
}

impl<P: ExecutionPort> EntryFlow<P> {
    /// The chain over `port`, whatever the modes say.
    pub fn over(settings: SharedOperationSnapshot, port: P) -> Self {
        Self {
            policy: entry_policy(&settings.execution),
            history: History::new(&settings.calibration),
            mids: MidWindow::new(&settings.barriers),
            settings,
            port,
            last_fusion_us: [None; 2],
            last_clock_period: None,
        }
    }

    #[must_use]
    pub const fn port(&self) -> &P {
        &self.port
    }

    pub fn port_mut(&mut self) -> &mut P {
        &mut self.port
    }

    /// One market observation at `now_us`; `book` is `None` while the
    /// book is not valid. Feeds the volatility window, ends the virtual
    /// paths that reached a barrier and lets the open position see it.
    pub fn observe(&mut self, now_us: UnixMicros, book: Option<&Book<'_>>) -> Vec<FlowRecord> {
        let mut records = Vec::new();
        if let Some(book) = book {
            self.mids.push(now_us, book.mid);
            let ended = self.history.observe(now_us, book.mid);
            records.extend(ended.into_iter().map(FlowRecord::Resolved));
        }
        let Some(position) = self.port.open_position() else {
            return records;
        };
        let exit = book.map(|book| exit_side(book, position.side));
        let tick = Tick {
            now_us,
            mark: book.map(|book| book.mid),
            observable: book.is_some(),
            passive_touch: exit.and_then(|levels| levels.first().map(|level| level.price)),
            spread_bps: book.map(|book| book.spread_bps),
            exit_impact: exit.map_or(DepthImpact::Unavailable, |levels| {
                sweep_impact(levels, position.quantity)
            }),
        };
        if let Ok(Some(report)) = self.port.observe(&tick) {
            records.push(FlowRecord::Trade(Box::new(report)));
        }
        records
    }

    /// One decision instant over a valid book: the clock control when its
    /// period turns, and the fusion's side when it names one.
    pub fn decide(&mut self, instant: &Instant, book: &Book<'_>) -> Vec<FlowRecord> {
        let mut records = Vec::new();
        let cadence = self.settings.cadence;
        let period_us = cadence.baseline_period_secs * MICROS_PER_SECOND;
        let period = instant.at_us / period_us.max(1);
        if self.last_clock_period != Some(period) {
            self.last_clock_period = Some(period);
            let side = control_side(instant.at_us, period_us);
            records.push(self.candidate(Source::Clock, side, instant, book));
        }
        if let Some(side) = instant.side {
            let last = &mut self.last_fusion_us[usize::from(side == Direction::Down)];
            let spacing_us = cadence.spacing_secs * MICROS_PER_SECOND;
            if last.is_none_or(|last| instant.at_us >= last.saturating_add(spacing_us)) {
                *last = Some(instant.at_us);
                records.push(self.candidate(Source::Fusion, side, instant, book));
            }
        }
        records
    }

    fn candidate(
        &mut self,
        source: Source,
        direction: Direction,
        instant: &Instant,
        book: &Book<'_>,
    ) -> FlowRecord {
        let keys = &self.settings;
        let side = trade_side(direction);
        let mut record = Candidate {
            at_us: instant.at_us,
            source,
            side,
            mid: book.mid,
            spread_bps: book.spread_bps,
            barriers: None,
            figures: None,
            assessment: None,
            advantage: None,
            verdict: Verdict::NoBarriers,
            settings_fingerprint: keys.fingerprint(),
        };
        let done = |record: Candidate| FlowRecord::Candidate(Box::new(record));
        let zone_ahead: Option<BasisPoints> = match direction {
            Direction::Up => instant.ceiling_bps,
            Direction::Down => instant.floor_bps,
        };
        let round_trip_bps = keys.execution.taker_fee_bps + keys.execution.maker_fee_bps;
        let sigma = self.mids.sigma_bps(instant.at_us);
        record.barriers =
            sigma.and_then(|sigma| place(sigma, zone_ahead, round_trip_bps, &keys.barriers));
        let Some(barriers) = record.barriers else {
            return done(record);
        };
        // The terms of this decision: built once, never changed.
        let terms = plan_terms(
            &keys.execution,
            &Placement {
                side,
                midpoint: book.mid,
                spread_bps: book.spread_bps,
                target_bps: barriers.target_bps,
                stop_bps: barriers.stop_bps,
            },
        );
        let impact = BookDepthImpact {
            bids: book.bids,
            asks: book.asks,
        };
        let Ok(figures) = compute_figures(&terms, &impact) else {
            record.verdict = Verdict::Unplanned;
            return done(record);
        };
        record.figures = Some(figures);
        let estimate = self.history.estimate(source, direction);
        record.assessment = estimate.and_then(|estimate| assess(&figures, &estimate));
        let path = VirtualPath::open(
            direction,
            book.mid,
            barriers.target_bps,
            barriers.stop_bps,
            instant.at_us,
            keys.barriers.horizon_secs * MICROS_PER_SECOND,
            keys.cadence.path_max_gap_secs * MICROS_PER_SECOND,
        );
        self.history.follow(source, direction, instant.at_us, path);
        if source == Source::Clock {
            record.verdict = Verdict::Observed;
            return done(record);
        }
        if let Some(assessment) = &record.assessment {
            let control = self.history.estimate(Source::Clock, direction);
            let control = control.and_then(|estimate| assess(&figures, &estimate));
            let verdict = control_advantage(&keys.control, assessment, control.as_ref());
            record.advantage = verdict.advantage();
            if verdict.vetoes() {
                record.verdict = Verdict::NoAdvantage;
                return done(record);
            }
        }
        if self.port.has_open_position() {
            record.verdict = Verdict::Busy;
            return done(record);
        }
        let view = EntryView {
            side,
            midpoint: book.mid,
            spread_bps: Some(book.spread_bps),
            book_age_us: Some(book.age_us),
            book_valid: true,
            impact: &impact,
        };
        let offer = Offer {
            name: NAME,
            now_us: instant.at_us,
            view: &view,
            utility: &EmpiricalUtility(estimate),
            policy: &self.policy,
            terms,
        };
        record.verdict = match self.port.open_under(&offer) {
            Ok(Answer::Opened) => Verdict::Opened,
            Ok(Answer::Vetoed(rules)) => Verdict::Vetoed(rules),
            Err(error) => Verdict::Refused(error),
        };
        done(record)
    }
}
