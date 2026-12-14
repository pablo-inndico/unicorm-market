#![cfg(test)]
use crate::decide_spec::{MIN_SAMPLES, Offer, calibration, offer_with, open_context, session};
use crate::{
    Algorithm, Assessment, ControlVerdict, LiveClock, Slots, StallWatch, WarmupFacts,
    control_advantage, warming,
};
use v2_entry_signals::{ContextBucket, PathOutcome};
use v2_execution_economics::FirstPassage;
use v2_operation_settings::{ControlSettings, OperationCandidate, WarmupSettings};
use v2_risk_contracts::{NetUtilityInput, TradeSide};

const S: u64 = 1_000_000;

fn facts(live_secs: u64, range_known: bool, trend_known: bool) -> WarmupFacts {
    WarmupFacts {
        live_us: live_secs * S,
        range_known,
        trend_known,
    }
}

#[test]
fn the_system_is_warming_until_every_required_history_exists() {
    let settings = WarmupSettings::default();
    assert_eq!(
        warming(&settings, &facts(599, true, true)),
        Some("live-observation")
    );
    assert_eq!(
        warming(&settings, &facts(600, false, true)),
        Some("hourly-range")
    );
    assert_eq!(
        warming(&settings, &facts(600, true, false)),
        Some("hourly-trend")
    );
    assert_eq!(warming(&settings, &facts(600, true, true)), None);
}

#[test]
fn live_observation_restarts_after_a_long_blind_interval() {
    let mut clock = LiveClock::new(30 * S);
    assert_eq!(clock.live_us(0), 0, "nothing observed yet");
    clock.observe(10 * S);
    clock.observe(400 * S - 380 * S);
    for second in 20..=700 {
        clock.observe(second * S);
    }
    assert_eq!(clock.live_us(700 * S), 690 * S);
    // A short blind spell is tolerated; a long one starts the count again.
    clock.observe(725 * S);
    assert_eq!(clock.live_us(725 * S), 715 * S);
    clock.observe(800 * S);
    assert_eq!(clock.live_us(800 * S), 0);
    assert_eq!(clock.live_us(900 * S), 0, "blind right now");
}

fn assessed(expected_bps: f64, uncertainty_bps: f64) -> Assessment {
    Assessment {
        probabilities: FirstPassage {
            target: 0.4,
            stop: 0.4,
            timeout: 0.2,
        },
        utility: NetUtilityInput {
            expected_bps,
            uncertainty_bps,
        },
        samples: 60,
    }
}

#[test]
fn the_advantage_is_the_utility_over_the_control_net_of_its_uncertainty() {
    let settings = ControlSettings::default();
    // 4 - (-2) = 6 bps of advantage; sqrt(3^2 + 4^2) = 5 bps of error.
    let verdict = control_advantage(&settings, &assessed(4.0, 3.0), Some(&assessed(-2.0, 4.0)));
    let ControlVerdict::Passed(advantage) = verdict else {
        panic!("{verdict:?}");
    };
    assert_eq!(advantage.control_expected_bps, -2.0);
    assert!((advantage.advantage_bps - 6.0).abs() < 1e-12);
    assert!((advantage.uncertainty_bps - 5.0).abs() < 1e-12);
    let strict = ControlSettings {
        min_advantage_bps: 1.5,
        ..settings
    };
    let verdict = control_advantage(&strict, &assessed(4.0, 3.0), Some(&assessed(-2.0, 4.0)));
    assert!(
        matches!(verdict, ControlVerdict::Insufficient(_)),
        "6 - 5 < 1.5"
    );
}

#[test]
fn a_signal_no_better_than_the_control_or_without_a_control_fails() {
    let settings = ControlSettings::default();
    let equal = control_advantage(&settings, &assessed(3.0, 1.0), Some(&assessed(3.0, 1.0)));
    assert!(matches!(equal, ControlVerdict::Insufficient(_)));
    let alone = control_advantage(&settings, &assessed(30.0, 1.0), None);
    assert_eq!(alone, ControlVerdict::NoControlSample);
    let off = ControlSettings {
        required: false,
        ..settings
    };
    let verdict = control_advantage(&off, &assessed(3.0, 1.0), None);
    assert_eq!(verdict, ControlVerdict::NotRequired);
}

fn decide_with(calibration: &crate::Calibration, warming: Option<&'static str>) -> crate::Decided {
    let settings = OperationCandidate::default().accept(3).unwrap();
    let offer = Offer {
        algorithm: Algorithm::Ofi,
        slots: Slots::default(),
        context: open_context(),
        settings: &settings,
        warming,
    };
    let mut session = session();
    session.measure_utility = true;
    session.measure_breakers = true;
    offer_with(&mut session, calibration, offer)
}

fn with_control(mut calibration: crate::Calibration, targets: usize) -> crate::Calibration {
    for index in 0..MIN_SAMPLES {
        let outcome = if index < targets {
            PathOutcome::Target
        } else {
            PathOutcome::Stop
        };
        let (baseline, long) = (Algorithm::Baseline, TradeSide::Long);
        calibration.record(baseline, long, ContextBucket::Open, outcome);
    }
    calibration
}

#[test]
fn while_warming_a_candidate_is_recorded_and_tracked_but_never_offered() {
    let good = with_control(
        calibration(Algorithm::Ofi, TradeSide::Long, MIN_SAMPLES - 2),
        10,
    );
    let decided = decide_with(&good, Some("hourly-range"));
    assert_eq!(decided.row.decision, "Warming");
    assert_eq!(
        decided.row.blocked_by.as_deref(),
        Some("WarmUp hourly-range")
    );
    assert!(decided.trade.is_none(), "not even as a measurement");
    assert!(
        decided.path.is_some(),
        "its outcome still feeds the samples"
    );
    assert!(decided.row.expected_bps.is_some());
    assert_eq!(decided.row.settings_revision, 3);
}

#[test]
fn a_signal_must_beat_the_control_of_its_side_before_risk_sees_it() {
    let signal = || calibration(Algorithm::Ofi, TradeSide::Long, MIN_SAMPLES - 2);
    let opened = decide_with(&with_control(signal(), 10), None);
    assert_eq!(opened.row.decision, "Opened");
    assert!(opened.row.advantage_bps.unwrap() > 0.0);
    assert!(opened.row.control_expected_bps.is_some());

    // The control did just as well: the market, not the signal, paid.
    let matched = decide_with(&with_control(signal(), MIN_SAMPLES - 2), None);
    assert_eq!(matched.row.decision, "Vetoed");
    let rule = matched.row.blocked_by.unwrap();
    assert!(rule.starts_with("ControlAdvantage Insufficient"), "{rule}");
    assert!(matched.trade.is_none());
    assert!(matched.path.is_some());

    let alone = decide_with(&signal(), None);
    assert_eq!(alone.row.decision, "Vetoed");
    assert_eq!(
        alone.row.blocked_by.as_deref(),
        Some("ControlAdvantage NoControlSample")
    );
}

#[test]
fn a_feed_that_goes_silent_is_reported_stalled_until_it_is_heard_again() {
    let mut watch = StallWatch::new(20 * S, 100 * S);
    assert!(!watch.stalled(120 * S), "silent exactly as long as allowed");
    assert!(watch.stalled(120 * S + 1));
    watch.heard(125 * S);
    assert!(!watch.stalled(140 * S));
    assert!(watch.stalled(146 * S));
}
