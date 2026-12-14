#![cfg(test)]
use crate::{Algorithm, Calibration, MarketView, Proposal, Slots, decide};
use v2_entry_signals::{ContextBucket, MarketContext, PathOutcome, RangePosition, Trend};
use v2_execution_economics::BookLevel;
use v2_operation_settings::{OperationCandidate, OperationSnapshot, SharedOperationSnapshot};
use v2_risk_contracts::{LegLiquidity, TradeSide};
use v2_risk_shadow::{Barriers, BookQuote};
use v2_risk_simulation::{Session, reference_terms};

pub(crate) const MIN_SAMPLES: usize = 50;
const T0: u64 = 20_796 * 86_400_000_000;

pub(crate) fn session() -> Session {
    let mut terms = reference_terms();
    terms.legs.entry = LegLiquidity::Taker;
    Session::new(terms, T0)
}

fn levels(start: f64, step: f64) -> Vec<BookLevel> {
    let level = |index: usize| BookLevel {
        price: start + step * index as f64,
        quantity: 5.0,
    };
    (0..20).map(level).collect()
}

fn proposal(algorithm: Algorithm, side: TradeSide) -> Proposal {
    Proposal {
        algorithm,
        side,
        value: 3.2,
        detail: "z 3.20".to_owned(),
    }
}

pub(crate) fn empty() -> Calibration {
    Calibration::new(&risk_only().calibration)
}

pub(crate) fn calibration(algorithm: Algorithm, side: TradeSide, targets: usize) -> Calibration {
    let mut calibration = empty();
    for index in 0..MIN_SAMPLES {
        let outcome = if index < targets {
            PathOutcome::Target
        } else {
            PathOutcome::Stop
        };
        calibration.record(algorithm, side, ContextBucket::Open, outcome);
    }
    calibration
}

/// Mid-range with a mild upward hour: an `Open` context for a long.
pub(crate) fn open_context() -> MarketContext {
    MarketContext {
        range_1h: Some(RangePosition {
            position: 0.5,
            to_high_bps: 40.0,
            to_low_bps: 40.0,
        }),
        trend_1h: Some(Trend {
            efficiency: 0.2,
            z: 0.4,
            change_bps: 12.0,
        }),
        vwap_deviation_bps: Some(-3.0),
        utc_hour: 15,
        ..MarketContext::default()
    }
}

fn offer(
    session: &mut Session,
    calibration: &Calibration,
    algorithm: Algorithm,
    position_open: bool,
) -> crate::Decided {
    offer_in(
        session,
        calibration,
        algorithm,
        position_open,
        open_context(),
    )
}

/// Settings of the specs that predate the control rule: it is off, so
/// they keep stating what Risk alone decides.
pub(crate) fn risk_only() -> SharedOperationSnapshot {
    let mut candidate = OperationCandidate::default();
    candidate.control.required = false;
    candidate.accept(1).unwrap()
}

pub(crate) struct Offer<'a> {
    pub algorithm: Algorithm,
    pub slots: Slots,
    pub context: MarketContext,
    pub settings: &'a OperationSnapshot,
    pub warming: Option<&'static str>,
}

pub(crate) fn offer_with(
    session: &mut Session,
    calibration: &Calibration,
    offer: Offer<'_>,
) -> crate::Decided {
    let (bids, asks) = (levels(49_999.9, -0.1), levels(50_000.1, 0.1));
    let view = MarketView {
        now_us: T0,
        quote: BookQuote {
            bid: 49_999.9,
            ask: 50_000.1,
            mid: 50_000.0,
            spread_bps: 0.04,
            age_us: 1_000,
        },
        bids: &bids,
        asks: &asks,
        barriers: Barriers {
            target_bps: 30.0,
            stop_bps: 20.0,
            sigma_bps: 20.0,
        },
        context: offer.context,
        settings: offer.settings,
        warming: offer.warming,
    };
    let proposal = proposal(offer.algorithm, TradeSide::Long);
    decide(session, calibration, &proposal, &view, offer.slots)
}

fn offer_in(
    session: &mut Session,
    calibration: &Calibration,
    algorithm: Algorithm,
    position_open: bool,
    context: MarketContext,
) -> crate::Decided {
    let offer = Offer {
        algorithm,
        slots: Slots {
            real_open: position_open,
            measured_open: false,
        },
        context,
        settings: &risk_only(),
        warming: None,
    };
    offer_with(session, calibration, offer)
}

#[test]
fn an_uncalibrated_signal_is_vetoed_and_still_tracked() {
    let decided = offer(&mut session(), &empty(), Algorithm::Ofi, false);
    let row = &decided.row;
    assert_eq!(row.decision, "Vetoed");
    assert!(
        row.blocked_by
            .as_deref()
            .unwrap()
            .contains("MissingPathAuthority")
    );
    assert_eq!(
        (row.samples, row.p_target, row.expected_bps),
        (None, None, None)
    );
    assert!(row.quantity.unwrap() > 0.0 && row.target_cost_quote.unwrap() > 0.0);
    assert_eq!(row.entry_liquidity.as_deref(), Some("Taker"));
    assert_eq!(row.target_liquidity.as_deref(), Some("Maker"));
    assert!(decided.trade.is_none());
    assert!(
        decided.path.is_some(),
        "the virtual path feeds the calibration"
    );
}

#[test]
fn a_favourable_calibration_opens_the_trade_and_records_the_probabilities() {
    let calibration = calibration(Algorithm::Ofi, TradeSide::Long, MIN_SAMPLES - 2);
    let decided = offer(&mut session(), &calibration, Algorithm::Ofi, false);
    let row = &decided.row;
    assert_eq!((row.decision, row.blocked_by.as_ref()), ("Opened", None));
    assert_eq!(row.samples, Some(MIN_SAMPLES as i64));
    let total = row.p_target.unwrap() + row.p_stop.unwrap() + row.p_timeout.unwrap();
    assert!((total - 1.0).abs() < 1e-12);
    assert!(row.expected_bps.unwrap() > row.uncertainty_bps.unwrap() + 0.5);
    assert!(decided.trade.is_some());
}

#[test]
fn an_unfavourable_calibration_is_vetoed_by_the_utility_threshold() {
    let calibration = calibration(Algorithm::Ofi, TradeSide::Long, 2);
    let decided = offer(&mut session(), &calibration, Algorithm::Ofi, false);
    assert_eq!(decided.row.decision, "Vetoed");
    let blocked = decided.row.blocked_by.unwrap();
    assert!(blocked.contains("UtilityBelowThreshold"), "{blocked}");
    assert!(decided.row.expected_bps.unwrap() < 0.0);
}

#[test]
fn the_baseline_is_observed_and_a_busy_slot_is_reported() {
    let calibration = calibration(Algorithm::Sweep, TradeSide::Long, MIN_SAMPLES);
    let baseline = offer(&mut session(), &calibration, Algorithm::Baseline, false);
    assert_eq!(baseline.row.decision, "Observed");
    assert!(baseline.trade.is_none() && baseline.path.is_some());
    let busy = offer(&mut session(), &calibration, Algorithm::Sweep, true);
    assert_eq!(busy.row.decision, "Busy");
    assert!(busy.trade.is_none() && busy.row.expected_bps.is_some());
}

#[test]
fn measurement_simulates_a_utility_veto_and_keeps_the_rule_on_the_record() {
    let calibration = calibration(Algorithm::Ofi, TradeSide::Long, 2);
    let mut session = session();
    session.measure_utility = true;
    let decided = offer(&mut session, &calibration, Algorithm::Ofi, false);
    assert_eq!(decided.row.decision, "Measured");
    let blocked = decided.row.blocked_by.unwrap();
    assert!(blocked.contains("NetUtility") && blocked.contains("UtilityBelowThreshold"));
    assert!(decided.trade.unwrap().state().counterfactual);
}

#[test]
fn the_context_and_the_basis_of_the_probabilities_are_recorded() {
    let calibration = calibration(Algorithm::Ofi, TradeSide::Long, MIN_SAMPLES - 2);
    let decided = offer(&mut session(), &calibration, Algorithm::Ofi, false);
    let row = &decided.row;
    assert_eq!(row.context_bucket, "open");
    assert_eq!(row.probability_basis, Some("bucket"));
    assert_eq!(
        (row.range_position_1h, row.to_high_1h_bps),
        (Some(0.5), Some(40.0))
    );
    assert_eq!(
        (row.trend_z_1h, row.vwap_deviation_bps),
        (Some(0.4), Some(-3.0))
    );
    assert_eq!((row.range_position_24h, row.utc_hour), (None, 15));
}

#[test]
fn a_bucket_without_its_own_sample_falls_back_to_the_pooled_estimate() {
    // 48 targets were measured in `Open`; this candidate is near the extreme.
    let calibration = calibration(Algorithm::Ofi, TradeSide::Long, MIN_SAMPLES - 2);
    let mut context = open_context();
    context.range_1h.as_mut().unwrap().position = 0.95;
    let decided = offer_in(&mut session(), &calibration, Algorithm::Ofi, false, context);
    assert_eq!(decided.row.context_bucket, "near-extreme");
    assert_eq!(decided.row.probability_basis, Some("pooled"));
    assert_eq!(decided.row.decision, "Opened");
}

#[test]
fn a_bucket_with_its_own_sample_overrides_the_pooled_estimate() {
    let mut calibration = calibration(Algorithm::Ofi, TradeSide::Long, MIN_SAMPLES - 2);
    for _ in 0..MIN_SAMPLES {
        let near = ContextBucket::NearExtreme;
        calibration.record(Algorithm::Ofi, TradeSide::Long, near, PathOutcome::Stop);
    }
    let mut context = open_context();
    context.range_1h.as_mut().unwrap().position = 0.95;
    let decided = offer_in(&mut session(), &calibration, Algorithm::Ofi, false, context);
    assert_eq!(decided.row.probability_basis, Some("bucket"));
    assert_eq!(
        decided.row.decision, "Vetoed",
        "its own bucket only ever stopped"
    );
}

fn offer_while_measuring(session: &mut Session, calibration: &Calibration) -> crate::Decided {
    let offer = Offer {
        algorithm: Algorithm::Ofi,
        slots: Slots {
            real_open: false,
            measured_open: true,
        },
        context: open_context(),
        settings: &risk_only(),
        warming: None,
    };
    offer_with(session, calibration, offer)
}

#[test]
fn an_open_measurement_never_keeps_an_approved_candidate_from_risk() {
    let calibration = calibration(Algorithm::Ofi, TradeSide::Long, MIN_SAMPLES - 2);
    let mut session = session();
    session.measure_utility = true;
    let decided = offer_while_measuring(&mut session, &calibration);
    assert_eq!(decided.row.decision, "Opened");
    assert!(!decided.trade.unwrap().state().counterfactual);
    assert!(
        session.measure_utility,
        "the operator's mode is left as it was"
    );
}

#[test]
fn only_one_measurement_runs_at_a_time_and_the_veto_is_still_recorded() {
    let calibration = calibration(Algorithm::Ofi, TradeSide::Long, 2);
    let mut session = session();
    session.measure_utility = true;
    let decided = offer_while_measuring(&mut session, &calibration);
    assert_eq!(decided.row.decision, "Vetoed");
    assert!(
        decided
            .row
            .blocked_by
            .unwrap()
            .contains("UtilityBelowThreshold")
    );
    assert!(decided.trade.is_none());
}
