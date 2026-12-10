use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_runtime_core::*;
fn settings() -> SharedSettingsSnapshot {
    SettingsPort::new()
        .restore(&FileSettingsRepository::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../audits/evidence/live-validation-pilot-2026-12-04/settings.snapshot"
        )))
        .unwrap()
        .unwrap()
}
#[test]
fn live_roles_keep_full_settings_and_a_finite_seal_gap() {
    let s = settings();
    let p = FrozenStudyProtocol::live_clock(s.clone(), 1_000_000, 16 * 1024 * 1024).unwrap();
    assert!(Arc::ptr_eq(p.settings(), &s));
    assert_eq!(p.timeline().test.end_us - 1_000_000, 112 * 3_600_000_000);
    assert_eq!(
        p.timeline().test.start_us - p.timeline().calibration.end_us,
        60_000_000
    );
    assert_eq!(
        p.test_blocks()[0].end_us - p.test_blocks()[0].start_us,
        36 * 3_600_000_000
    );
    assert_eq!(p.policy_version(), LIVE_STUDY_VERSION);
    assert_eq!(STUDY_TEST_ROWS, [166, 167, 167]);
}
#[test]
fn scheduled_and_actual_clocks_are_distinct_without_backdating() {
    let p = FrozenStudyProtocol::live_clock(settings(), 1_000_000, 16 * 1024 * 1024).unwrap();
    let start = p.timeline().test.start_us;
    let mut q = LiveSchedule::new(p).unwrap();
    let r = q.poll(start + 17).unwrap().unwrap();
    assert_eq!(r.scheduled_us, start);
    assert_eq!(r.actual_us, start + 17);
    assert_eq!(r.deadline_us, start + 17 + 600_000_000);
    assert!(q.poll(start + 18).unwrap().is_none());
    assert!(q.poll(start).is_err());
}
#[test]
fn late_slots_are_counted_and_future_slots_are_not_filled_retroactively() {
    let p = FrozenStudyProtocol::live_clock(settings(), 1_000_000, 16 * 1024 * 1024).unwrap();
    let start = p.timeline().test.start_us;
    let mut q = LiveSchedule::new(p).unwrap();
    assert!(q.poll(start + 500_001).unwrap().is_none());
    assert!(q.missed() > 0);
    let r = q.poll(start + 605_000_000).unwrap().unwrap();
    assert_eq!(r.block, Some(0));
    assert_eq!(r.slot_in_block, 1);
}
#[test]
fn a_single_advance_cannot_extend_the_registered_end() {
    let p = FrozenStudyProtocol::live_clock(settings(), 1_000_000, 16 * 1024 * 1024).unwrap();
    let end = p.timeline().test.end_us;
    let mut q = LiveSchedule::new(p).unwrap();
    assert!(q.poll(end + 1).unwrap().is_none());
    assert!(q.finished());
    assert!(q.missed() <= 4096);
}
#[test]
fn frozen_v1_boundaries_and_policy_stay_unchanged() {
    let p = FrozenStudyProtocol::v1(settings(), 1, 16 * 1024 * 1024).unwrap();
    assert_eq!(p.policy_version(), STUDY_POLICY_VERSION);
    assert_eq!(p.timeline().calibration.end_us, p.timeline().test.start_us);
    assert_eq!(p.timeline().test.end_us - 1, 756 * 605_000_000);
}
