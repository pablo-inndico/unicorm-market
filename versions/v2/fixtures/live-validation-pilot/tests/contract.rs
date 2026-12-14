use live_validation_pilot::*;
use std::sync::Arc;
use v2_runtime_core::*;
#[test]
fn the_pilot_keeps_the_full_settings_and_refuses_a_predictive_claim() {
    let s = SettingsPort::new().apply(pilot_candidate()).unwrap();
    let p = Pilot::new(s.clone(), 100).unwrap();
    assert!(Arc::ptr_eq(p.settings(), &s));
    assert_eq!(p.deadline_us(), 900_000_100);
    assert_eq!(p.disposition(), "INCONCLUSIVE");
    assert!(!s.candidate().dataset_policy.enabled);
    assert!(!s.candidate().observation_policy.companion_recording_enabled);
    assert!(s.candidate().adaptive_model.enabled);
    assert!(s.candidate().book_analysis.enabled);
    assert_eq!(s.candidate().operation_horizon_us, 600_000_000);
    assert!(p.requested_bytes().unwrap() <= PILOT_BYTES);
}
#[test]
fn identity_time_and_capacity_limits_never_silently_relabel_samples() {
    let s = SettingsPort::new().apply(pilot_candidate()).unwrap();
    let mut p = Pilot::new(s.clone(), 100).unwrap();
    let sample = Sample::empty(100, s.revision(), s.fingerprint());
    p.push(sample.clone()).unwrap();
    let mut wrong = sample.clone();
    wrong.fingerprint += 1;
    assert_eq!(p.push(wrong), Err("SETTINGS_CHANGED"));
    let mut old = sample.clone();
    old.observed_at_us = 99;
    assert_eq!(p.push(old), Err("CLOCK_REVERSED"));
    let mut late = sample.clone();
    late.observed_at_us = p.deadline_us() + 1;
    assert_eq!(p.push(late), Err("PILOT_ENDED"));
    for _ in 1..MAX_SAMPLES {
        p.push(sample.clone()).unwrap();
    }
    assert_eq!(p.push(sample), Err("CAPACITY"));
    assert_eq!(p.samples().len(), MAX_SAMPLES);
}
