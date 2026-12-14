//! What the chain reads of a decision instant and what it records.
use v2_direction_host::{Call, Measurement};
use v2_entry_signals::Direction;
use v2_entry_signals::pieces::ChannelAt;
use v2_execution_economics::BookLevel;
use v2_execution_port::ExecutionError;
use v2_risk_contracts::{LegLiquidity, PlanFigures, RuleId, RuleOutcome, TradeSide};
use v2_risk_simulation::TradeReport;
use v2_runtime_core::{BasisPoints, DurationMicros, PriceQuotePerBase, Ratio, UnixMicros};

use crate::{Advantage, Assessment, Barriers, ChannelRole, Resolved, Source};

/// One decision instant of the direction layer, as the chain reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Instant {
    /// Exchange time of the decision.
    pub at_us: UnixMicros,
    /// The side the fusion named, if any.
    pub side: Option<Direction>,
    /// Distance to the nearest zone above and below the price.
    pub ceiling_bps: Option<BasisPoints>,
    pub floor_bps: Option<BasisPoints>,
    /// The local channel at the decision, when it is on and covered.
    pub channel: Option<ChannelAt>,
    /// Strength of the side the fusion named, a fraction; zero for none.
    pub strength: f64,
    pub settings_fingerprint: u64,
    /// The push on the band the price was visiting, when one was read.
    pub push: Option<v2_direction_host::PressureRow>,
    /// The way the move goes on, when the move state reads `continues`.
    pub continues: Option<Direction>,
    /// Raw readings of the instant, kept with the fusion's follow-ups.
    pub picture: v2_direction_host::Picture,
    /// The side of a thesis the slow context contradicted, when that is
    /// why the fusion named none (`ThesisContextConflict`).
    pub thesis: Option<Direction>,
}

impl Instant {
    /// The instant of a measurement of the direction host.
    #[must_use]
    pub fn of(measurement: &Measurement) -> Self {
        let (side, strength) = match measurement.call() {
            Call::Side {
                direction,
                strength,
            } => (Some(direction), strength),
            Call::NoTrade(_) => (None, 0.0),
        };
        let zones = measurement.zones();
        let distance = |zone: Option<v2_entry_signals::Zone>| zone.map(|zone| zone.distance_bps());
        Self {
            at_us: measurement.instant_us(),
            side,
            ceiling_bps: distance(zones.and_then(|zones| zones.ceiling())),
            floor_bps: distance(zones.and_then(|zones| zones.floor())),
            channel: measurement.channel(),
            strength,
            settings_fingerprint: measurement.settings_fingerprint(),
            push: measurement.pressure(),
            continues: {
                let state = measurement.move_state();
                (state.label() == v2_entry_signals::MoveLabel::Continues)
                    .then(|| state.direction())
                    .flatten()
            },
            picture: measurement.picture(),
            thesis: conflicted_thesis(measurement),
        }
    }
}

/// The thesis side when the context contradicted it.
fn conflicted_thesis(measurement: &Measurement) -> Option<Direction> {
    use v2_direction_host::NoCall;
    use v2_entry_signals::NoTrade;
    let conflicted = matches!(
        measurement.call(),
        Call::NoTrade(NoCall::Fusion(NoTrade::ThesisContextConflict))
    );
    let net = measurement
        .agreement()
        .thesis_net()
        .filter(|_| conflicted)?;
    if net > 0.0 {
        Some(Direction::Up)
    } else if net < 0.0 {
        Some(Direction::Down)
    } else {
        None
    }
}

/// The valid book at an instant, best level first on each side.
#[derive(Clone, Copy, Debug)]
pub struct Book<'a> {
    pub mid: PriceQuotePerBase,
    pub spread_bps: BasisPoints,
    /// Time since the last depth update.
    pub age_us: DurationMicros,
    pub bids: &'a [BookLevel],
    pub asks: &'a [BookLevel],
}

/// What became of a candidate.
#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    /// No volatility yet.
    NoBarriers,
    /// The opposing zone is nearer than the room the costs need.
    ZoneTooClose,
    /// A rebound whose target leaves less than
    /// `channel.min_net_target_quote` after every cost.
    NetTargetTooSmall,
    /// Followed like every candidate, but not opened: reward to risk
    /// after costs is below `structure.min_reward_risk_to_open`.
    RewardRiskTooLow,
    /// The cost plan could not be built; nothing is decided on partial costs.
    Unplanned,
    /// A control candidate: followed, never offered.
    Observed,
    /// No advantage over the clock control; it never reached Risk.
    NoAdvantage,
    /// A position is open: one at a time.
    Busy,
    /// Entry Risk vetoed it: every blocking rule, in table order.
    Vetoed(Vec<(RuleId, RuleOutcome)>),
    Opened,
    /// A rebound rests a limit at the touch; the outcome follows in a later
    /// record of the same candidate.
    Resting,
    /// The resting limit was not traded through within `channel.rest_us`.
    NotFilled,
    /// The port refused for a reason of its own.
    Refused(ExecutionError),
}

/// One candidate with everything its decision rested on.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub at_us: UnixMicros,
    pub source: Source,
    pub side: TradeSide,
    pub mid: PriceQuotePerBase,
    pub spread_bps: BasisPoints,
    pub barriers: Option<Barriers>,
    /// Whether the chain placed the virtual resting order at the touch.
    pub resting_placed: bool,
    /// What the candidate was to the local channel and how it entered;
    /// `None` for the clock control.
    pub channel: Option<ChannelTag>,
    /// Planned net target quote divided by the positive planned net stop loss.
    pub reward_risk: Option<Ratio>,
    pub figures: Option<PlanFigures>,
    pub assessment: Option<Assessment>,
    pub advantage: Option<Advantage>,
    pub verdict: Verdict,
    pub settings_fingerprint: u64,
}

/// A fusion candidate's place in the local channel and its entry leg.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChannelTag {
    pub role: ChannelRole,
    /// A scheduled open or close or a volatility burst.
    pub hot: bool,
    /// Maker rests a limit at the touch; taker crosses at once.
    pub entry: LegLiquidity,
}

/// A position a previous process left open is followed again: nobody
/// watched it between its last save and the first event of this process.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Resumption {
    /// Exchange time of the first event seen after the restart.
    pub at_us: UnixMicros,
    /// Exchange time of the last save before the stop.
    pub last_seen_us: UnixMicros,
    /// Length of the blind gap between the two.
    pub blind_us: DurationMicros,
}

/// Everything the chain produces, in the order it happened.
#[derive(Clone, Debug, PartialEq)]
pub enum FlowRecord {
    Candidate(Box<Candidate>),
    /// The virtual path of an earlier candidate ended.
    Resolved(Resolved),
    /// The simulated position closed.
    Trade(Box<TradeReport>),
    /// The resting variant of an earlier candidate ended. MEASUREMENT.
    Passive(crate::PassiveResolved),
    /// The open position of a previous process is followed again.
    Resumed(Resumption),
    /// The first hour of a fusion proposal ended. MEASUREMENT ONLY.
    Followed(Box<crate::Followup>),
    /// The shadow position opened or closed. MEASUREMENT ONLY.
    Supervised(crate::Supervised),
    /// The conviction-managed position changed. MEASUREMENT ONLY.
    Exposure(Box<crate::ExposureChange>),
}

impl FlowRecord {
    /// Earliest exchange observation that can contribute this fact to a report.
    #[must_use]
    pub fn observed_at_us(&self) -> UnixMicros {
        match self {
            Self::Candidate(c) => c.at_us,
            Self::Resolved(r) => r.resolved_at_us,
            Self::Passive(r) => r.resolved_at_us,
            Self::Trade(t) => t.closed_at_us,
            Self::Resumed(r) => r.at_us,
            Self::Followed(f) => f.ended_at_us,
            Self::Supervised(crate::Supervised::Opened(open)) => open.opened_at_us,
            Self::Supervised(crate::Supervised::Closed(close)) => close.closed_at_us,
            Self::Exposure(change) => change.at_us,
        }
    }
}
