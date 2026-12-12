//! The chain: one decision instant in, candidates, verdicts and trades out.
use v2_entry_signals::{Direction, VirtualPath, control_side};
use v2_execution_economics::BookDepthImpact;
use v2_execution_port::{Answer, ExecutionPort, Offer};
use v2_operation_settings::SharedOperationSnapshot;
use v2_risk_contracts::TradeSide;
use v2_risk_simulation::{EntryPolicy, EntryView};
use v2_runtime_core::{MICROS_PER_SECOND, UnixMicros};

use crate::record::{Book, Candidate, FlowRecord, Instant, Verdict};
use crate::terms::Placement;
use crate::{
    Around, EmpiricalUtility, History, MidWindow, NoPlace, PassiveBook, PassiveKeys, PassiveOrder,
    Source, assess, control_advantage, entry_policy, place_on_structure, plan_terms,
};

mod observation;

/// The simulation chain over an execution port.
pub struct EntryFlow<P> {
    settings: SharedOperationSnapshot,
    policy: EntryPolicy,
    port: P,
    history: History,
    mids: MidWindow,
    /// Resting variants of the candidates. MEASUREMENT ONLY.
    passive: PassiveBook,
    /// Last fusion candidate per side, up then down.
    last_fusion_us: [Option<UnixMicros>; 2],
    last_clock_period: Option<u64>,
    /// Last save of a position resumed and not yet seen again.
    resumed_seen_us: Option<UnixMicros>,
}

pub(crate) const NAME: &str = "fusion";

const fn trade_side(direction: Direction) -> TradeSide {
    match direction {
        Direction::Up => TradeSide::Long,
        Direction::Down => TradeSide::Short,
    }
}

fn passive_keys(settings: &SharedOperationSnapshot) -> PassiveKeys {
    PassiveKeys {
        timeout_us: settings.direction.passive.timeout_us,
        tick_quote: settings.direction.passive.tick_quote,
        horizon_us: settings.barriers.horizon_secs * MICROS_PER_SECOND,
        max_gap_us: settings.cadence.path_max_gap_secs * MICROS_PER_SECOND,
        capacity: settings.calibration.capacity,
    }
}

impl<P: ExecutionPort> EntryFlow<P> {
    /// The chain over `port`, whatever the modes say.
    pub fn over(settings: SharedOperationSnapshot, port: P) -> Self {
        Self {
            policy: entry_policy(&settings.execution),
            history: History::new(&settings.calibration, settings.direction.history.memory_us),
            mids: MidWindow::new(&settings.barriers),
            passive: PassiveBook::new(passive_keys(&settings)),
            settings,
            port,
            last_fusion_us: [None; 2],
            last_clock_period: None,
            resumed_seen_us: None,
        }
    }

    /// The chain continuing a position last saved at `last_seen_us`.
    #[must_use]
    pub const fn resuming(mut self, last_seen_us: UnixMicros) -> Self {
        self.resumed_seen_us = Some(last_seen_us);
        self
    }

    #[must_use]
    pub const fn port(&self) -> &P {
        &self.port
    }

    pub fn port_mut(&mut self) -> &mut P {
        &mut self.port
    }

    /// One decision instant over a valid book: the clock control when its
    /// period turns, and the fusion's side when it names one.
    pub fn decide(&mut self, instant: &Instant, book: &Book<'_>) -> Vec<FlowRecord> {
        let mut records = Vec::new();
        let impact = BookDepthImpact {
            bids: book.bids,
            asks: book.asks,
        }
        .cached();
        let cadence = self.settings.cadence;
        let period_us = cadence.baseline_period_secs * MICROS_PER_SECOND;
        let period = instant.at_us / period_us.max(1);
        if self.last_clock_period != Some(period) {
            self.last_clock_period = Some(period);
            let side = control_side(instant.at_us, period_us);
            records.push(self.candidate(Source::Clock, side, instant, book, &impact));
        }
        if let Some(side) = instant.side {
            let last = &mut self.last_fusion_us[usize::from(side == Direction::Down)];
            let spacing_us = cadence.spacing_secs * MICROS_PER_SECOND;
            if last.is_none_or(|last| instant.at_us >= last.saturating_add(spacing_us)) {
                *last = Some(instant.at_us);
                records.push(self.candidate(Source::Fusion, side, instant, book, &impact));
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
        impact: &dyn v2_risk_contracts::ImpactSource,
    ) -> FlowRecord {
        use v2_execution_port::ExecutionError::{PlanUnavailable, RewardRiskUnavailable};
        let keys = &self.settings;
        let side = trade_side(direction);
        let mut record = Candidate {
            at_us: instant.at_us,
            source,
            side,
            mid: book.mid,
            spread_bps: book.spread_bps,
            barriers: None,
            resting_placed: false,
            reward_risk: None,
            figures: None,
            assessment: None,
            advantage: None,
            verdict: Verdict::NoBarriers,
            settings_fingerprint: keys.fingerprint(),
        };
        let done =
            |record, verdict| FlowRecord::Candidate(Box::new(Candidate { verdict, ..record }));
        let zones = Around::of(direction, instant.ceiling_bps, instant.floor_bps);
        let round_trip_bps = keys.execution.taker_fee_bps + keys.execution.maker_fee_bps;
        let Some(sigma) = self.mids.sigma_bps(instant.at_us) else {
            return done(record, Verdict::NoBarriers);
        };
        let structure = &keys.direction.structure;
        let barriers =
            match place_on_structure(sigma, zones, round_trip_bps, &keys.barriers, structure) {
                Ok(barriers) => barriers,
                Err(NoPlace::NoVolatility) => return done(record, Verdict::NoBarriers),
                Err(NoPlace::ZoneTooClose) => return done(record, Verdict::ZoneTooClose),
            };
        record.barriers = Some(barriers);
        let touch = match direction {
            Direction::Up => book.bids.first(),
            Direction::Down => book.asks.first(),
        };
        if let Some(touch) = touch {
            self.passive.place(PassiveOrder {
                source,
                side: direction,
                placed_at_us: instant.at_us,
                limit_price: touch.price,
                target_bps: barriers.target_bps,
                stop_bps: barriers.stop_bps,
            });
            record.resting_placed = true;
        }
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
        let estimate = self.history.estimate(source, direction);
        let view = EntryView {
            side,
            midpoint: book.mid,
            spread_bps: Some(book.spread_bps),
            book_age_us: Some(book.age_us),
            book_valid: true,
            impact,
        };
        let offer = Offer {
            name: NAME,
            now_us: instant.at_us,
            view: &view,
            utility: &EmpiricalUtility(estimate),
            policy: &self.policy,
            terms,
        };
        let prepared = match offer.prepare() {
            Ok(plan) => plan,
            Err(error) => return done(record, Verdict::Refused(PlanUnavailable(error))),
        };
        let figures = prepared.figures();
        record.figures = Some(*figures);
        record.reward_risk = prepared.reward_risk();
        record.assessment = estimate.and_then(|estimate| assess(figures, &estimate));
        let Some(ratio) = record.reward_risk else {
            return done(record, Verdict::Refused(RewardRiskUnavailable));
        };
        if source == Source::Clock {
            return done(record, Verdict::Observed);
        }
        // Followed above whatever its ratio; opened only if it pays.
        if !(ratio > 0.0 && ratio >= structure.min_reward_risk_to_open) {
            return done(record, Verdict::RewardRiskTooLow);
        }
        if let Some(assessment) = &record.assessment {
            let control = self.history.estimate(Source::Clock, direction);
            let control = control.and_then(|estimate| assess(figures, &estimate));
            let verdict = control_advantage(&keys.control, assessment, control.as_ref());
            record.advantage = verdict.advantage();
            if verdict.vetoes() {
                return done(record, Verdict::NoAdvantage);
            }
        }
        if self.port.has_open_position() {
            return done(record, Verdict::Busy);
        }
        let verdict = match self.port.open_prepared(&prepared) {
            Ok(Answer::Opened) => Verdict::Opened,
            Ok(Answer::Vetoed(rules)) => Verdict::Vetoed(rules),
            Err(error) => Verdict::Refused(error),
        };
        done(record, verdict)
    }
}
