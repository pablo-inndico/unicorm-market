mod study_common;
use std::sync::Arc;
use study_common::*;
use v2_analysis_contracts::*;
use v2_market_analysis::*;

#[test]
fn native_ridge_coefficients_fit_only_prefix_and_frozen_digests_ignore_test_outcomes() {
    let f = fixture();
    let (p, mut s) = prefix(&f, false);
    assert!((s.models()[2].artifact().coefficients[4] - 15.).abs() < 1e-8);
    let pins: Vec<_> = s.models().iter().map(|m| m.digest()).collect();
    let (input, c) = sample(&f, p.timeline().test.start_us, 10000., 600, 0.5);
    s.capture_origin(input, &c).unwrap();
    let forecast = s.records().last().unwrap().predictions;
    let (input, c) = sample(
        &f,
        c.as_of_us + c.settings.candidate().operation_horizon_us,
        10500.,
        601,
        0.5,
    );
    s.observe(input, &c).unwrap();
    assert_eq!(s.records().last().unwrap().predictions, forecast);
    assert_eq!(
        s.models().iter().map(|m| m.digest()).collect::<Vec<_>>(),
        pins
    );
    assert_eq!(s.seal_models(c.as_of_us), Err(StudyError::AlreadySealed));
    let report = s.finish(p.timeline().test.end_us).unwrap();
    assert_eq!(
        report
            .models()
            .iter()
            .map(|m| m.digest())
            .collect::<Vec<_>>(),
        pins
    );
    for m in report.models() {
        assert!(m.artifact().manifest.calibration_through_us < p.timeline().test.start_us);
    }
}
#[test]
fn idealized_algorithm_witness_accepts_without_creating_predictive_admission() {
    let f = fixture();
    let (p, mut s) = prefix(&f, false);
    let baseline_bytes = s.requested_bytes().unwrap();
    let mut timings = Vec::with_capacity(500);
    let mut index = 0;
    for (block, &count) in p.test_blocks().iter().zip(&STUDY_TEST_ROWS) {
        for j in 0..count {
            let at = block.start_us + j as u64 * p.origin_stride_us();
            let x = if index % 2 == 0 { 0.95 } else { -0.95 };
            let seq = 600 + index as u64 * 2;
            let (input, c) = sample(&f, at, 10000., seq, x);
            let weak = Arc::downgrade(&input);
            let timer = std::time::Instant::now();
            s.capture_origin(input, &c).unwrap();
            timings.push(timer.elapsed().as_micros());
            assert!(weak.upgrade().is_none());
            let q = s.records().last().unwrap().predictions[2].unwrap();
            let y = match index % 10 {
                0 => q.q10_bps - 1.,
                1 => q.q90_bps + 1.,
                _ => q.q50_bps,
            };
            let (input, c) = sample(
                &f,
                at + c.settings.candidate().operation_horizon_us,
                10000. + y,
                seq + 1,
                x,
            );
            s.observe(input, &c).unwrap();
            assert_eq!(s.requested_bytes().unwrap(), baseline_bytes);
            index += 1;
        }
    }
    let timer = std::time::Instant::now();
    let r = s.finish(p.timeline().test.end_us).unwrap();
    let finish_us = timer.elapsed().as_micros();
    timings.sort();
    println!(
        "STUDY_SYNTHETIC_ONLY origins=756 test=500 capture_p50_us={} capture_p95_us={} capture_p99_us={} capture_max_us={} finish_us={} requested_bytes={} disposition={:?}",
        timings[249],
        timings[474],
        timings[494],
        timings[499],
        finish_us,
        r.requested_bytes,
        r.disposition
    );
    assert_eq!(r.disposition, ResearchDisposition::AcceptedForResearch);
    assert!((r.metrics[2].as_ref().unwrap().coverage - 0.8).abs() < 1e-9);
    assert!(
        r.models()
            .iter()
            .all(|m| m.artifact().manifest.admission.is_none())
    );
    assert_eq!(r.metrics[2].as_ref().unwrap().strata[1].count, 0);
    assert!(
        r.metrics[2].as_ref().unwrap().strata[1]
            .mean_pinball_bps
            .is_none()
    );
}
#[test]
fn zero_comparator_loss_is_rejected_without_division_or_fake_confidence() {
    let f = fixture();
    let (p, mut s) = prefix(&f, true);
    let mut index = 0;
    for (block, &count) in p.test_blocks().iter().zip(&STUDY_TEST_ROWS) {
        for j in 0..count {
            let at = block.start_us + j as u64 * p.origin_stride_us();
            let seq = 600 + index * 2;
            let (input, c) = sample(&f, at, 10000., seq, 0.5);
            s.capture_origin(input, &c).unwrap();
            let (input, c) = sample(
                &f,
                at + c.settings.candidate().operation_horizon_us,
                10000.,
                seq + 1,
                0.5,
            );
            s.observe(input, &c).unwrap();
            index += 1;
        }
    }
    let r = s.finish(p.timeline().test.end_us).unwrap();
    assert_eq!(r.reason, StudyReason::ZeroComparatorLoss);
    assert_eq!(r.disposition, ResearchDisposition::Rejected);
    assert!(r.relative_improvement.is_none());
    assert!(r.paired_improvement_ci.is_none());
}
#[test]
fn enough_rows_without_any_supported_contiguous_block_never_fall_back_to_iid() {
    let f = fixture();
    let (p, mut s) = prefix(&f, false);
    let mut index = 0;
    for (block, &count) in p.test_blocks().iter().zip(&STUDY_TEST_ROWS) {
        for j in 0..count {
            let at = block.start_us + j as u64 * (p.origin_stride_us() - 1);
            let seq = 600 + index * 2;
            let (input, c) = sample(&f, at, 10000., seq, 0.5);
            s.capture_origin(input, &c).unwrap();
            let (input, c) = sample(
                &f,
                at + c.settings.candidate().operation_horizon_us,
                10015.,
                seq + 1,
                0.5,
            );
            s.observe(input, &c).unwrap();
            index += 1;
        }
    }
    let r = s.finish(p.timeline().test.end_us).unwrap();
    assert_eq!(r.counts.matched_test, 500);
    assert_eq!(r.reason, StudyReason::UnsupportedDependence);
    assert_eq!(r.disposition, ResearchDisposition::Inconclusive);
    assert!(r.paired_improvement_ci.is_none());
}
#[test]
fn source_watermark_failure_is_preserved_without_erasing_valid_b1_inputs() {
    let f = fixture();
    let p = FrozenStudyProtocol::v1(f.1.settings.clone(), NOW, 16 * 1024 * 1024).unwrap();
    let mut s = StatisticalStudy::new(p.clone()).unwrap();
    let (input, mut c) = sample(&f, NOW, 10000., 20, 0.5);
    c.sources[1].sequence += 1;
    s.capture_origin(input, &c).unwrap();
    let row = &s.records()[0];
    assert!(row.eligible[1]);
    assert!(!row.eligible[2]);
    assert_eq!(row.input_reasons[4], InputReason::OutOfOrder);
    assert!(
        row.input_reasons[..4]
            .iter()
            .all(|r| *r == InputReason::None)
    );
}
#[test]
fn fixed_4096_capacity_keeps_existing_labels_and_releases_every_native_lease() {
    let f = fixture();
    let p = FrozenStudyProtocol::v1(f.1.settings.clone(), NOW, 16 * 1024 * 1024).unwrap();
    let mut s = StatisticalStudy::new(p.clone()).unwrap();
    let bytes = s.requested_bytes().unwrap();
    for i in 0..4096 {
        let (input, c) = sample(&f, NOW + i, 10000., 20 + i, 0.5);
        let weak = Arc::downgrade(&input);
        s.capture_origin(input, &c).unwrap();
        assert!(weak.upgrade().is_none());
    }
    let (input, c) = sample(&f, NOW + 4096, 10000., 4116, 0.5);
    assert!(s.capture_origin(input, &c).is_err());
    let end = NOW + c.settings.candidate().operation_horizon_us;
    let (input, c) = sample(&f, end - 1, 10010., 4117, 0.5);
    s.observe(input, &c).unwrap();
    s.advance(end + 4096).unwrap();
    assert_eq!(s.recorded(), 4096);
    assert!(
        s.timeline()
            .rows()
            .iter()
            .all(|r| matches!(r.state, EvaluationLabelState::Matured(_)))
    );
    assert_eq!(s.requested_bytes().unwrap(), bytes);
    assert!(bytes < 16 * 1024 * 1024);
}
