//! Deterministic scenario catalogue (doc 08, section 5).
use crate::Fault;
use v2_execution_economics::PlanTerms;
use v2_risk_contracts::{
    FeeProfileSource, FeeSchedule, InstrumentFilters, LegPolicy, OperatorLimits, TradeSide,
};
use v2_runtime_core::{DurationMicros, PriceQuotePerBase};

/// One simulated trade: a price path, a venue fault and a blind window.
#[derive(Clone, Debug)]
pub struct Scenario {
    pub name: &'static str,
    pub side: TradeSide,
    pub fault: Fault,
    /// Piecewise-linear mark path as (offset from entry, price).
    pub path: Vec<(DurationMicros, PriceQuotePerBase)>,
    /// Offsets between which the local process cannot observe the market.
    pub blind: Option<(DurationMicros, DurationMicros)>,
}

impl Scenario {
    /// Mark price at `offset_us` after the entry.
    pub fn mark(&self, offset_us: DurationMicros) -> PriceQuotePerBase {
        let mut previous = self.path[0];
        for &point in &self.path {
            if offset_us <= point.0 {
                let span = (point.0 - previous.0).max(1) as f64;
                let weight = (offset_us - previous.0) as f64 / span;
                return previous.1 + (point.1 - previous.1) * weight;
            }
            previous = point;
        }
        previous.1
    }
    pub fn is_blind(&self, offset_us: DurationMicros) -> bool {
        self.blind
            .is_some_and(|(from, to)| offset_us >= from && offset_us < to)
    }
}

const S: u64 = 1_000_000;
const MID: f64 = 100_000.0;

/// The built-in scenarios. Entry at 100,000; target +30 bps; stop -16 bps.
pub fn catalogue() -> Vec<Scenario> {
    let long = |name, fault, path: Vec<(u64, f64)>, blind| Scenario {
        name,
        side: TradeSide::Long,
        fault,
        path,
        blind,
    };
    vec![
        long(
            "target",
            Fault::None,
            vec![(0, MID), (120 * S, 100_320.0)],
            None,
        ),
        long(
            "stop",
            Fault::None,
            vec![(0, MID), (90 * S, 99_800.0)],
            None,
        ),
        long(
            "timeout",
            Fault::None,
            vec![(0, MID), (700 * S, 100_070.0)],
            None,
        ),
        long(
            "blind-hold-then-target",
            Fault::None,
            vec![(0, MID), (60 * S, 99_900.0), (300 * S, 100_320.0)],
            Some((20 * S, 200 * S)),
        ),
        long(
            "blind-past-deadline",
            Fault::None,
            vec![(0, MID), (800 * S, 100_100.0)],
            Some((500 * S, 660 * S)),
        ),
        long(
            "blind-stop-at-venue",
            Fault::None,
            vec![(0, MID), (60 * S, 99_800.0)],
            Some((10 * S, 400 * S)),
        ),
        long(
            "protection-rejected",
            Fault::Reject,
            vec![(0, MID), (60 * S, 100_050.0)],
            None,
        ),
        long(
            "venue-silent",
            Fault::Silence,
            vec![(0, MID), (60 * S, 100_050.0)],
            None,
        ),
        long(
            "gapped-stop",
            Fault::None,
            vec![
                (0, MID),
                (30 * S, 99_990.0),
                (30 * S + 100_000, 99_540.0),
                (60 * S, 99_540.0),
            ],
            None,
        ),
        Scenario {
            name: "short-target",
            side: TradeSide::Short,
            fault: Fault::None,
            path: vec![(0, MID), (120 * S, 99_680.0)],
            blind: None,
        },
    ]
}

/// Reference candidate of the design study (doc 03, section 7): capital
/// 1,200, margin 300, leverage x10, maker 2 bps, taker 5 bps, target 30 bps,
/// stop 16 bps. Illustrative values, not account facts.
pub fn reference_terms() -> PlanTerms {
    PlanTerms {
        capital_quote: 1_200.0,
        exposure_fraction: 0.25,
        leverage: 10.0,
        max_notional_quote: 5_000.0,
        loss_fraction: 0.006_25,
        side: TradeSide::Long,
        origin_midpoint: MID,
        target_distance_bps: 30.0,
        stop_distance_bps: 16.0,
        size_scale: 1.0,
        fees: FeeSchedule {
            maker_bps: 2.0,
            taker_bps: 5.0,
            source: FeeProfileSource::SessionConfiguration,
        },
        legs: LegPolicy::default(),
        limits: OperatorLimits::default(),
        filters: Some(InstrumentFilters {
            quantity_step: 0.001,
            min_quantity: 0.001,
            min_notional_quote: 100.0,
        }),
        origin_spread_bps: Some(0.01),
        crossed_funding_rate: None,
    }
}
