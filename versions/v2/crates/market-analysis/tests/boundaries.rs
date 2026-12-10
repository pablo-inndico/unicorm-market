mod common;
use common::*;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;

#[test]
fn all_five_owners_retain_the_actual_applied_settings_allocation() {
    let s = settings();
    let a = BookProfile::new(s.clone());
    let b = BookImbalance::new(s.clone());
    let c = BookStructure::new(s.clone());
    let d = BookPersistence::new(s.clone());
    let e = BookRecovery::new(s.clone());
    for actual in [
        a.settings(),
        b.settings(),
        c.settings(),
        d.settings(),
        e.settings(),
    ] {
        assert!(Arc::ptr_eq(actual, &s));
    }
}
#[test]
fn invalid_source_values_do_not_enter_any_calculator() {
    let s = settings();
    let mut i = input(s.clone(), &[(9995., 2.)], &[(10005., 2.)], 1000);
    let mut levels = i.market.bids.to_vec();
    levels[0].quantity = f64::NAN;
    Arc::make_mut(&mut i.market).bids = levels.into();
    assert_eq!(i.admit(&s, 1000).unwrap_err(), AnalysisError::InvalidGrid);
}
#[test]
fn both_temporal_owners_reject_duplicated_input_before_mutating_state() {
    let s = settings();
    let i = input(
        s.clone(),
        &[(9995., 100.), (9900., 1.)],
        &[(10005., 1.), (10100., 1.)],
        1000,
    );
    let frame = i.admit(&s, 1000).unwrap();
    let profile = BookProfile::new(s.clone()).calculate(&frame).unwrap();
    let mut p = BookPersistence::new(s.clone());
    let mut r = BookRecovery::new(s.clone());
    p.update(&frame, &profile).unwrap();
    r.update(&frame).unwrap();
    let frame = i.admit(&s, 101000).unwrap();
    let profile = BookProfile::new(s.clone()).calculate(&frame).unwrap();
    assert_eq!(
        p.update(&frame, &profile).unwrap_err(),
        AnalysisError::Duplicate
    );
    assert_eq!(r.update(&frame).unwrap_err(), AnalysisError::Duplicate);
}

#[test]
fn explicit_input_invalidation_cannot_bridge_a_brief_unknown_source_interval() {
    let s = settings();
    let mut p = BookPersistence::new(s.clone());
    let mut r = BookRecovery::new(s.clone());
    for (t, q) in [(1000, 100.), (101000, 60.)] {
        let i = input(
            s.clone(),
            &[(9995., q), (9900., 1.)],
            &[(10005., 1.), (10100., 1.)],
            t,
        );
        let f = i.admit(&s, t).unwrap();
        let profile = BookProfile::new(s.clone()).calculate(&f).unwrap();
        p.update(&f, &profile).unwrap();
        r.update(&f).unwrap();
    }
    p.invalidate();
    r.invalidate();
    let i = input(
        s.clone(),
        &[(9995., 100.), (9900., 1.)],
        &[(10005., 1.), (10100., 1.)],
        201000,
    );
    let f = i.admit(&s, 201000).unwrap();
    let profile = BookProfile::new(s.clone()).calculate(&f).unwrap();
    let a = p.update(&f, &profile).unwrap();
    let b = r.update(&f).unwrap();
    assert!(a
        .anchors
        .iter()
        .all(|x| x.current_sampled_run_us == 0 && !x.ready));
    assert!(b.bids.iter().all(|x| x.episode.is_none()));
}
