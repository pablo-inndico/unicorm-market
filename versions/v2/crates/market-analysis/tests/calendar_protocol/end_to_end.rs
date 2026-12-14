use super::*;
#[test]
fn calendar_v3_full_future_study_requires_its_own_private_admission() {
    let f = live_fixture();
    let settings = f.1.settings.clone();
    let p =
        FrozenStudyProtocol::calendar_live_clock(settings.clone(), NOW, 16 * 1024 * 1024).unwrap();
    let mut study = LiveProcedureStudy::new(p.clone()).unwrap();
    let mut seq = 100;
    let mut at = NOW;
    while at < p.timeline().calibration.end_us {
        seq += 1;
        let y = 10000. * (price(at + 600_000_000) / price(at) - 1.);
        let x = common::rebuilt(&f, at, seq, y / 200., 1);
        study.observe(x.0, &x.1, None, || at).unwrap();
        at += 5_000_000;
    }
    study.advance(p.timeline().calibration.end_us).unwrap();
    let active = model(
        settings.clone(),
        p.timeline().test.end_us + 3_600_000_000,
        BaselineModel::C1,
    );
    for (block, required) in STUDY_TEST_ROWS.into_iter().enumerate() {
        for i in 0..required {
            let slot = i + i / 10; // Real calendar gaps remain explicit.
            let at = p.test_blocks()[block].start_us + slot as u64 * p.origin_stride_us() + 17;
            let noise = [-2., -0.8, -0.6, -0.4, -0.2, 0.2, 0.4, 0.6, 0.8, 2.][i % 10];
            let y = 10000. * (price(at + 600_000_000) / price(at) - 1.);
            seq += 1;
            let x = common::rebuilt(&f, at, seq, (y - noise) / 200., seq);
            study.observe(x.0, &x.1, Some(&active), || at).unwrap();
            seq += 1;
            let end = at + 600_000_000;
            let x = common::rebuilt(&f, end, seq, 0., seq);
            study.observe(x.0, &x.1, Some(&active), || end).unwrap();
            assert!(
                !study.has_irreversible_dependence_gap(),
                "raw epochs do not impose v2 run support on v3"
            );
            assert_eq!(Arc::strong_count(&active), 1);
        }
    }
    let end = p.timeline().test.end_us;
    study.advance(end).unwrap();
    let report = study.report().unwrap();
    assert_eq!(report.paired, STUDY_TEST_ROWS);
    assert_eq!(
        study.state(),
        LiveStudyState::Accepted,
        "{:?}",
        report.reason
    );
    let inference = report.calendar_inference.as_ref().unwrap();
    assert!(inference.bands.iter().all(|b| b.improvement.lower_bps > 0.));
    assert_eq!(inference.policy, CALENDAR_DEPENDENCE_VERSION);
    let registry = ModelRegistry::new();
    registry.reset(settings.clone()).unwrap();
    let reference = model(settings.clone(), end + 3_600_000_000, BaselineModel::B0);
    registry.install_reference(reference, end + 1).unwrap();
    assert!(registry.qualified_lease(&settings, end + 2).is_none());
    registry
        .admit_procedure(study.qualification().unwrap().clone(), end + 2)
        .unwrap();
    let qualified = registry.qualified_lease(&settings, end + 3).unwrap();
    assert!(
        qualified
            .model
            .manifest()
            .admission
            .as_ref()
            .unwrap()
            .report_id
            .starts_with(&format!("procedure:{CALENDAR_LIVE_STUDY_VERSION}:"))
    );
    assert!(Arc::ptr_eq(qualified.model.settings(), &settings));
    assert!(study.requested_bytes().unwrap() <= 16 * 1024 * 1024);
}
