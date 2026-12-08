//! NEW artificial-only inference oracles. Never empirical or trading evidence.
mod sampled_live_common;
use sampled_live_common::*;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
#[path = "calendar_protocol/common.rs"]
mod common;
#[path = "calendar_protocol/end_to_end.rs"]
mod end_to_end;

fn protocol() -> Arc<FrozenStudyProtocol> {
    FrozenStudyProtocol::calendar_live_clock(live_fixture().1.settings, NOW, 16 * 1024 * 1024)
        .unwrap()
}
fn pairs(p: &FrozenStudyProtocol, sparse: bool) -> Vec<LivePairedScore> {
    let mut rows = Vec::new();
    for (block, n) in STUDY_TEST_ROWS.into_iter().enumerate() {
        for i in 0..n {
            let slot = i + if sparse { i / 10 } else { 0 };
            rows.push(LivePairedScore {
                scheduled_us: p.test_blocks()[block].start_us + slot as u64 * p.origin_stride_us(),
                epochs: [
                    Some(([1; 32], 1)),
                    Some(([2; 32], i as u64 + 1)),
                    Some(([3; 32], slot as u64 + 1)),
                ],
                block,
                improvement_bps: 2.,
                covered: i % 5 != 0,
            });
        }
    }
    rows
}
#[test]
fn calendar_v3_keeps_same_settings_counts_and_frozen_chronology() {
    let p = protocol();
    let old = FrozenStudyProtocol::sampled_live_clock(p.settings().clone(), NOW, 16 * 1024 * 1024)
        .unwrap();
    assert_eq!(p.policy_version(), CALENDAR_LIVE_STUDY_VERSION);
    assert_ne!(p.policy_version(), old.policy_version());
    assert!(p.uses_sampled_context());
    assert!(Arc::ptr_eq(p.settings(), old.settings()));
    assert_eq!(p.timeline().test.end_us, old.timeline().test.end_us);
    assert_eq!(p.origin_stride_us(), 605_000_000);
    assert_eq!(STUDY_TEST_ROWS, [166, 167, 167]);
    assert_eq!(p.settings().fingerprint(), 9736351449346336694);
    assert!(LiveProcedureStudy::new(p).is_ok());
}
#[test]
fn calendar_v3_real_epoch_changes_do_not_create_statistical_independence_or_refusal() {
    let p = protocol();
    let rows = pairs(&p, false);
    assert!(
        live_paired_intervals(&rows, p.origin_stride_us())
            .unwrap()
            .is_none()
    );
    let ci = calendar_paired_intervals(&rows, &p)
        .unwrap()
        .expect("valid raw reconstruction cannot alone invalidate calendar inference");
    assert_eq!(ci.policy, CALENDAR_DEPENDENCE_VERSION);
    assert!((ci.improvement.lower_bps - 2.).abs() < 1e-12);
    assert_eq!(ci.bands.map(|b| b.length), [10, 20]);
    assert_eq!(ci.support.map(|s| s.selected), STUDY_TEST_ROWS);
    assert!(ci.support[0].observed_epoch_changes[2] > 100);
}
#[test]
fn calendar_v3_missing_slots_keep_original_spacing_and_support() {
    let p = protocol();
    let rows = pairs(&p, true);
    let ci = calendar_paired_intervals(&rows, &p)
        .unwrap()
        .expect("gaps are retained as time, not dropped fragments");
    assert_eq!(ci.support[0].prefix_slots, 182);
    assert_eq!(ci.support[0].longest_unselected_gap, 1);
    assert_eq!(ci.support[0].post_quota_slots, 32);
    assert!(ci.support[0].occupied_l20_cells >= 9);
    assert!(ci.improvement.lower_bps > 0.);
}
#[test]
fn calendar_v3_source_routes_and_generation_presence_remain_mandatory() {
    let p = protocol();
    let mut rows = pairs(&p, false);
    rows[100].epochs[1] = Some(([9; 32], 2));
    assert!(matches!(
        calendar_paired_intervals(&rows, &p),
        Err(InputReason::WrongSource)
    ));
    rows[100].epochs[1] = None;
    assert!(matches!(
        calendar_paired_intervals(&rows, &p),
        Err(InputReason::MissingProvenance)
    ));
}
#[test]
fn calendar_v3_count_lattice_and_protocol_are_not_relaxed() {
    let p = protocol();
    let mut rows = pairs(&p, false);
    assert!(
        calendar_paired_intervals(&rows[..499], &p)
            .unwrap()
            .is_none()
    );
    rows[10].scheduled_us += 1;
    assert!(matches!(
        calendar_paired_intervals(&rows, &p),
        Err(InputReason::WrongScope)
    ));
    let old = FrozenStudyProtocol::sampled_live_clock(p.settings().clone(), NOW, 16 * 1024 * 1024)
        .unwrap();
    assert!(matches!(
        calendar_paired_intervals(&pairs(&p, false), &old),
        Err(InputReason::WrongDefinition)
    ));
}
#[test]
fn calendar_v3_nonfinite_score_never_yields_uncertainty() {
    let p = protocol();
    let mut rows = pairs(&p, false);
    rows[17].improvement_bps = f64::NAN;
    assert!(calendar_paired_intervals(&rows, &p).is_err());
}
#[test]
fn calendar_v3_fixed_seed_is_epoch_invariant_and_preserves_bad_performance() {
    let p = protocol();
    let mut rows = pairs(&p, true);
    for (i, row) in rows.iter_mut().enumerate() {
        row.improvement_bps = -2. + 0.1 * (i as f64).sin();
    }
    let first = calendar_paired_intervals(&rows, &p).unwrap().unwrap();
    for row in &mut rows {
        for e in row.epochs.iter_mut().flatten() {
            e.1 = 1;
        }
    }
    let second = calendar_paired_intervals(&rows, &p).unwrap().unwrap();
    assert_eq!(
        first.improvement.lower_bps.to_bits(),
        second.improvement.lower_bps.to_bits()
    );
    assert_eq!(
        first.improvement.upper_bps.to_bits(),
        second.improvement.upper_bps.to_bits()
    );
    assert!(
        first.improvement.upper_bps < 0.,
        "uncertainty must not manufacture positive gain"
    );
    for b in first.bands {
        assert!(first.improvement.lower_bps <= b.improvement.lower_bps);
    }
}
#[test]
fn calendar_v3_real_loss_and_foreign_settings_remain_unsafe() {
    let f = live_fixture();
    let p = FrozenStudyProtocol::calendar_live_clock(f.1.settings.clone(), NOW, 16 * 1024 * 1024)
        .unwrap();
    let mut study = LiveProcedureStudy::new(p).unwrap();
    let x = common::rebuilt(&f, NOW, 100, 0., 1);
    study.observe(x.0, &x.1, None, || NOW).unwrap();
    study
        .suspend_reference(NOW + 1, InputReason::InvalidBook)
        .unwrap();
    // Revised 2026-12-08: a v3 label closes after its half-cadence endpoint grace.
    study.advance(NOW + 602_500_000).unwrap();
    assert!(matches!(
        study.inner().timeline().rows()[0].state,
        EvaluationLabelState::Excluded(_)
    ));
    let (mut input, mut c) = common::rebuilt(&f, NOW + 605_000_000, 101, 0., 2);
    let foreign = Arc::new((*f.1.settings).clone());
    Arc::make_mut(&mut input).settings = foreign.clone();
    c.settings = foreign;
    assert!(matches!(
        study.observe(input, &c, None, || NOW + 605_000_000),
        Err(StudyError::Input(InputReason::ForeignSettings))
    ));
    assert!(study.qualification().is_none());
}

/// Only the live calendar campaign takes the half-cadence endpoint grace;
/// earlier sampled protocols keep their frozen deadline rule.
#[test]
fn calendar_v3_studies_take_half_a_cadence_of_endpoint_grace() {
    let p = protocol();
    let cadence = p.settings().operation_profile().policy.decision_cadence_us;
    let study = StatisticalStudy::new(p.clone()).unwrap();
    assert_eq!(study.timeline().endpoint_grace_us(), cadence / 2);
    let old = FrozenStudyProtocol::sampled_live_clock(p.settings().clone(), NOW, 16 * 1024 * 1024)
        .unwrap();
    let study = StatisticalStudy::new(old).unwrap();
    assert_eq!(study.timeline().endpoint_grace_us(), 0);
}
