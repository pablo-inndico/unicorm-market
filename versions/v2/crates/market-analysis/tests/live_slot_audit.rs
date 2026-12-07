use v2_analysis_contracts::*;
use v2_market_analysis::*;
use v2_runtime_core::*;
#[test]
fn every_failed_or_missed_intended_slot_has_an_identity_without_a_fabricated_origin() {
    let s = SettingsPort::new()
        .restore(&FileSettingsRepository::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../audits/evidence/live-validation-pilot-2026-12-04/settings.snapshot"
        )))
        .unwrap()
        .unwrap();
    let p = FrozenStudyProtocol::live_clock(s, 10_000_000_000, 16 * 1024 * 1024).unwrap();
    let start = p.timeline().fit.start_us;
    let mut study = LiveProcedureStudy::new(p).unwrap();
    study
        .unavailable_input(start, InputReason::MissingInput)
        .unwrap();
    study
        .unavailable_input(start + 15_500_001, InputReason::Capacity)
        .unwrap();
    let slots = study.slot_audit();
    assert_eq!(
        slots.iter().map(|x| x.number).collect::<Vec<_>>(),
        vec![0, 1, 2, 3]
    );
    assert!(
        slots
            .iter()
            .all(|x| x.native_origin_us.is_none() && x.record.is_none())
    );
    assert_eq!(study.inner().recorded(), 0);
    assert!(study.qualification().is_none());
}
