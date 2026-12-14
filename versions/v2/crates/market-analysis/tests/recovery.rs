mod common;
use common::*;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;

#[test]
fn frozen_episode_measures_progress_and_observed_recovery_bracket() {
    let s = settings();
    let mut c = BookRecovery::new(s.clone());
    assert!(Arc::ptr_eq(c.settings(), &s));
    let mut result = None;
    for (t, qty) in [(1000, 100.), (101000, 60.), (201000, 80.), (301000, 96.)] {
        let i = input(
            s.clone(),
            &[(9995., qty), (9900., 1.)],
            &[(10005., 1.), (10100., 1.)],
            t,
        );
        let r = c.update(&i.admit(&s, t).unwrap()).unwrap();
        if t == 201000 {
            close(r.bids[0].episode.as_ref().unwrap().progress, 0.5);
        }
        result = Some(r);
    }
    let e = result.unwrap().bids[0].episode.clone().unwrap();
    close(e.progress, 0.9);
    assert_eq!(e.state, RecoveryState::Recovered);
    assert_eq!(e.observed_bracket_us, Some((201000, 301000)));
}
#[test]
fn absolute_price_merge_does_not_create_flow_when_the_midpoint_moves() {
    let s = settings();
    let mut c = BookRecovery::new(s.clone());
    for (t, ask) in [(1000, 10005.), (101000, 10015.)] {
        let i = input(
            s.clone(),
            &[(9995., 2.), (9990., 3.), (9900., 1.)],
            &[(ask, 1.), (10100., 1.)],
            t,
        );
        let r = c.update(&i.admit(&s, t).unwrap()).unwrap();
        if t > 1000 {
            for b in &r.bids {
                let x = b.changes.value().unwrap();
                close(x.addition_quote, 0.);
                close(x.reduction_quote, 0.);
            }
        }
    }
}
#[test]
fn sampled_gap_does_not_complete_an_old_recovery_episode() {
    let s = settings();
    let mut c = BookRecovery::new(s.clone());
    for (t, qty) in [(1000, 100.), (101000, 60.), (501000, 100.)] {
        let i = input(
            s.clone(),
            &[(9995., qty), (9900., 1.)],
            &[(10005., 1.), (10100., 1.)],
            t,
        );
        let r = c.update(&i.admit(&s, t).unwrap()).unwrap();
        if t == 501000 {
            assert!(r.bids[0].episode.is_none());
            assert_eq!(
                r.bids[0].changes,
                Reading::Unavailable(BookReason::UnknownInterval)
            );
        }
    }
}

#[test]
fn lost_near_region_reanchors_explicitly_without_transferring_an_episode() {
    let s = settings();
    let mut c = BookRecovery::new(s.clone());
    let old = input(
        s.clone(),
        &[(9995., 100.), (9900., 1.)],
        &[(10005., 1.), (10100., 1.)],
        1000,
    );
    c.update(&old.admit(&s, 1000).unwrap()).unwrap();
    let new = input(
        s.clone(),
        &[(10995., 60.), (10900., 1.)],
        &[(11005., 1.), (11100., 1.)],
        101000,
    );
    let r = c.update(&new.admit(&s, 101000).unwrap()).unwrap();
    assert_eq!(r.anchor.sequence, 101000);
    assert!(r.bids.iter().all(|b| b.episode.is_none()));
    assert_eq!(
        r.bids[0].changes,
        Reading::Unavailable(BookReason::UnknownInterval)
    );
}

#[test]
fn deeper_depletion_and_over_recovery_keep_the_original_denominator() {
    let s = settings();
    let mut c = BookRecovery::new(s.clone());
    for (t, qty, expected) in [
        (1000, 100., None),
        (101000, 60., Some(0.)),
        (201000, 50., Some(-0.25)),
        (301000, 110., Some(1.25)),
    ] {
        let i = input(
            s.clone(),
            &[(9995., qty), (9900., 1.)],
            &[(10005., 1.), (10100., 1.)],
            t,
        );
        let r = c.update(&i.admit(&s, t).unwrap()).unwrap();
        if let Some(expected) = expected {
            close(r.bids[0].episode.as_ref().unwrap().progress, expected);
        }
    }
}

#[test]
fn zero_predecessor_is_not_a_depletion_and_observed_changes_keep_quote_units() {
    let s = settings();
    let mut c = BookRecovery::new(s.clone());
    let old = input(
        s.clone(),
        &[(9990., 3.), (9900., 1.)],
        &[(10010., 1.), (10100., 1.)],
        1000,
    );
    c.update(&old.admit(&s, 1000).unwrap()).unwrap();
    let new = input(
        s.clone(),
        &[(9995., 2.), (9990., 2.), (9900., 1.)],
        &[(10005., 1.), (10100., 1.)],
        101000,
    );
    let r = c.update(&new.admit(&s, 101000).unwrap()).unwrap();
    close(r.bids[0].changes.value().unwrap().addition_quote, 19990.);
    close(r.bids[1].changes.value().unwrap().reduction_quote, 9990.);
    assert!(r.bids[0].episode.is_none());
}

#[test]
fn unresolved_episode_is_censored_at_the_fast_window_boundary() {
    let s = settings();
    let mut c = BookRecovery::new(s.clone());
    let mut last = None;
    for k in 0..=1201 {
        let t = 1000 + k * 100000;
        let qty = if k == 0 { 100. } else { 60. };
        let i = input(
            s.clone(),
            &[(9995., qty), (9900., 1.)],
            &[(10005., 1.), (10100., 1.)],
            t,
        );
        last = Some(c.update(&i.admit(&s, t).unwrap()).unwrap());
    }
    let e = last.unwrap().bids[0].episode.clone().unwrap();
    assert_eq!(e.state, RecoveryState::Censored);
    assert!(e.observed_bracket_us.is_none());
}
