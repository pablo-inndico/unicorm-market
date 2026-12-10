mod common;
use common::*;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;

fn sample(
    s: v2_runtime_core::SharedSettingsSnapshot,
    at: u64,
    present: bool,
) -> (BookInput, DepthProfile) {
    let bids = if present {
        vec![(9998., 4.), (9996., 1.), (9900., 1.)]
    } else {
        vec![(9998., 0.01), (9996., 4.), (9900., 1.)]
    };
    let i = input(s.clone(), &bids, &[(10002., 1.), (10100., 1.)], at);
    let p = BookProfile::new(s.clone())
        .calculate(&i.admit(&s, at).unwrap())
        .unwrap();
    (i, p)
}
#[test]
fn sampled_occupancy_and_run_span_do_not_claim_continuous_order_survival() {
    let s = settings();
    let mut tracker = BookPersistence::new(s.clone());
    assert!(Arc::ptr_eq(tracker.settings(), &s));
    let mut result = None;
    for (t, present) in [
        (1000, true),
        (101000, true),
        (201000, true),
        (301000, false),
    ] {
        let (i, p) = sample(s.clone(), t, present);
        result = Some(tracker.update(&i.admit(&s, t).unwrap(), &p).unwrap());
    }
    let r = result.unwrap();
    let a = r.anchors.iter().find(|x| x.price == 9998.).unwrap();
    close(a.occupancy_proxy.value().unwrap(), 2. / 3.);
    assert_eq!(a.longest_sampled_run_us, 200000);
    assert_eq!(a.current_sampled_run_us, 0);
    assert!(!a.ready);
}
#[test]
fn missed_cadence_and_new_source_generation_cannot_inherit_age() {
    let s = settings();
    let mut tracker = BookPersistence::new(s.clone());
    for t in [1000, 101000] {
        let (i, p) = sample(s.clone(), t, true);
        tracker.update(&i.admit(&s, t).unwrap(), &p).unwrap();
    }
    let (i, p) = sample(s.clone(), 501000, true);
    let r = tracker.update(&i.admit(&s, 501000).unwrap(), &p).unwrap();
    assert_eq!(r.anchors[0].current_sampled_run_us, 0);
    assert!(!r.anchors[0].ready);
    let (mut i, _) = sample(s.clone(), 601000, true);
    Arc::make_mut(&mut i.market).source_generation = 2;
    let p = BookProfile::new(s.clone())
        .calculate(&i.admit(&s, 601000).unwrap())
        .unwrap();
    let r = tracker.update(&i.admit(&s, 601000).unwrap(), &p).unwrap();
    assert!(r.anchors.iter().all(|x| x.longest_sampled_run_us == 0));
}

#[test]
fn readiness_requires_the_actual_full_window_and_measured_time_coverage() {
    let s = settings();
    let mut tracker = BookPersistence::new(s.clone());
    let mut last = None;
    for k in 0..=1200 {
        let t = 1000 + k * 100000;
        let (i, p) = sample(s.clone(), t, true);
        last = Some(tracker.update(&i.admit(&s, t).unwrap(), &p).unwrap());
    }
    let a = last
        .unwrap()
        .anchors
        .into_iter()
        .find(|x| x.price == 9998.)
        .unwrap();
    assert!(a.ready);
    assert_eq!(a.temporal_coverage_bps, 10000);
    close(a.occupancy_proxy.value().unwrap(), 1.);
    assert_eq!(a.current_sampled_run_us, 120000000);
}

#[test]
fn changing_rank_keeps_the_same_price_anchor() {
    let s = settings();
    let mut tracker = BookPersistence::new(s.clone());
    let (i, p) = sample(s.clone(), 1000, true);
    tracker.update(&i.admit(&s, 1000).unwrap(), &p).unwrap();
    let i = input(
        s.clone(),
        &[(9999., 0.01), (9998., 4.), (9996., 1.), (9900., 1.)],
        &[(10001., 0.01), (10002., 1.), (10100., 1.)],
        101000,
    );
    let p = BookProfile::new(s.clone())
        .calculate(&i.admit(&s, 101000).unwrap())
        .unwrap();
    let r = tracker.update(&i.admit(&s, 101000).unwrap(), &p).unwrap();
    assert_eq!(
        r.anchors
            .iter()
            .find(|x| x.price == 9998.)
            .unwrap()
            .current_sampled_run_us,
        100000
    );
}

#[test]
fn anchor_capacity_is_explicit_and_expired_prices_do_not_donate_their_age() {
    let s = settings();
    let mut tracker = BookPersistence::new(s.clone());
    let mut last = None;
    for k in 0..3 {
        let offset = f64::from(k);
        let t = 1000 + k as u64 * 100000;
        let i = input(
            s.clone(),
            &[
                (9999. - offset, 4.),
                (9994. - offset, 4.),
                (9975. - offset, 4.),
                (9900., 0.01),
            ],
            &[
                (10001. + offset, 4.),
                (10006. + offset, 4.),
                (10025. + offset, 4.),
                (10100., 0.01),
            ],
            t,
        );
        let p = BookProfile::new(s.clone())
            .calculate(&i.admit(&s, t).unwrap())
            .unwrap();
        last = Some(tracker.update(&i.admit(&s, t).unwrap(), &p).unwrap());
    }
    let r = last.unwrap();
    assert!(r.capacity_limited);
    assert_eq!(r.anchors.len(), 16);
    let (i, p) = sample(s.clone(), 120301000, true);
    let r = tracker
        .update(&i.admit(&s, 120301000).unwrap(), &p)
        .unwrap();
    assert!(!r.capacity_limited);
    assert!(r
        .anchors
        .iter()
        .all(|x| x.current_sampled_run_us == 0 && !x.ready));
}
