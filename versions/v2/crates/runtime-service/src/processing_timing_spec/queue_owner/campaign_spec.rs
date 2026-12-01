//! New sustained-profile proofs; accepted short/core cases remain untouched.
use super::{
    campaign::{CAPACITY, Campaign, SHARDS},
    recorder::{CaptureError, Recorder},
    spec_fixture::*,
    *,
};
fn setup() -> (SharedSettingsSnapshot, Box<State>, Campaign) {
    let s = settings();
    let primary = Box::new(State::new(s.clone()));
    let c = Campaign::new(&s);
    (s, primary, c)
}
fn complete(c: &mut Campaign, primary: &mut State, s: &SharedSettingsSnapshot, k: Key) {
    for e in events(k, ordinary()) {
        c.record(primary, s, e).unwrap();
    }
}
#[test]
fn more_than_256_full_keys_and_adversarial_strides_use_global_storage() {
    let (s, mut p, mut c) = setup();
    for i in 1..=600 {
        complete(&mut c, &mut p, &s, key(&s, i * 8));
    }
    let v = c.summary(&p).unwrap();
    assert_eq!(
        (v.events, v.occupied, v.matched, v.cpu_complete),
        (1800, 600, 600, 600)
    );
    assert_eq!(v.by_kind, [600, 0]);
    assert!(v.first_fault.is_none());
    assert!(c.matched(&p, key(&s, 4800)).is_some());
}
#[test]
fn pending_key_stays_on_its_shard_after_that_shard_fills() {
    let (s, mut p, mut c) = setup();
    for i in 1..=256 {
        complete(&mut c, &mut p, &s, key(&s, i));
    }
    let k = key(&s, 257);
    let e = events(k, ordinary());
    c.record(&mut p, &s, e[1]).unwrap();
    for i in 258..=512 {
        complete(&mut c, &mut p, &s, key(&s, i));
    }
    assert_eq!(c.summary(&p).unwrap().pending, 1);
    c.record(&mut p, &s, e[2]).unwrap();
    c.record(&mut p, &s, e[0]).unwrap();
    assert_eq!(
        (
            c.summary(&p).unwrap().matched,
            c.summary(&p).unwrap().pending
        ),
        (512, 0)
    );
    assert_eq!(c.matched(&p, k).unwrap().key, k);
}
#[test]
fn global_2048_capacity_preserves_existing_keys_and_refuses_2049_without_eviction() {
    let (s, mut p, mut c) = setup();
    for i in 1..=(SHARDS * FLOW_CAPACITY) as u64 {
        complete(&mut c, &mut p, &s, key(&s, i));
    }
    let v = c.summary(&p).unwrap();
    assert_eq!((v.occupied, v.matched), (2048, 2048));
    assert_eq!(
        c.record(&mut p, &s, events(key(&s, 2049), ordinary())[0]),
        Err(FlowFault::Capacity)
    );
    assert_eq!(c.summary(&p).unwrap().occupied, 2048);
    assert_eq!(
        c.summary(&p).unwrap().first_fault,
        Some(FlowFault::Capacity)
    );
    let k = key(&s, 2048);
    assert!(c.matched(&p, k).is_some());
    assert_eq!(
        c.record(&mut p, &s, events(k, ordinary())[1]),
        Err(FlowFault::Duplicate)
    );
    assert!(c.matched(&p, k).is_none());
    assert_eq!(c.summary(&p).unwrap().faulted, 1);
}
#[test]
fn faulted_key_remains_identifiable_after_a_later_shard_is_used() {
    let (s, mut p, mut c) = setup();
    for i in 1..=512 {
        complete(&mut c, &mut p, &s, key(&s, i));
    }
    let e = events(key(&s, 257), ordinary())[1];
    assert_eq!(c.record(&mut p, &s, e), Err(FlowFault::Duplicate));
    complete(&mut c, &mut p, &s, key(&s, 513));
    assert_eq!(c.record(&mut p, &s, e), Err(FlowFault::Duplicate));
    let v = c.summary(&p).unwrap();
    assert_eq!((v.occupied, v.faulted), (513, 1));
}
#[test]
fn full_header_distinguishes_equal_numeric_identifiers() {
    let (s, mut p, mut c) = setup();
    let a = key(&s, 3);
    let mut b = a;
    b.header.sample.source.source_generation = 2;
    complete(&mut c, &mut p, &s, a);
    complete(&mut c, &mut p, &s, b);
    assert_eq!(c.summary(&p).unwrap().matched, 2);
    assert_eq!(c.matched(&p, a).unwrap().key, a);
    assert_eq!(c.matched(&p, b).unwrap().key, b);
}
#[test]
fn all_shards_share_the_entire_arc_and_reject_an_equal_foreign_arc() {
    let (s, mut p, mut c) = setup();
    assert!(std::sync::Arc::ptr_eq(&p.settings, &s));
    assert!(
        c.others
            .iter()
            .all(|p| std::sync::Arc::ptr_eq(&p.settings, &s))
    );
    let other = settings();
    assert_eq!(s.fingerprint(), other.fingerprint());
    assert_eq!(
        c.record(&mut p, &other, events(key(&s, 3), ordinary())[0]),
        Err(FlowFault::Settings)
    );
    assert_eq!(c.summary(&p).unwrap().events, 0);
    assert_eq!(
        c.summary(&p).unwrap().first_fault,
        Some(FlowFault::Settings)
    );
}
#[test]
fn merged_counts_reject_overflow_instead_of_fabricating_zero() {
    let (s, mut p, mut c) = setup();
    complete(&mut c, &mut p, &s, key(&s, 3));
    assert_eq!(c.summary(&p).unwrap().events, 3);
    p.events = u64::MAX;
    c.others[0].events = 1;
    assert!(c.summary(&p).is_none());
}
#[test]
fn each_maximum_keeps_its_own_complete_record_across_shards() {
    let (s, mut p, mut c) = setup();
    for i in 1..=256 {
        complete(&mut c, &mut p, &s, key(&s, i));
    }
    let a = key(&s, 257);
    let b = key(&s, 258);
    let d = key(&s, 259);
    for (k, t) in [
        (a, times(10, 110, 111, 112, 113, 114)),
        (b, times(10, 11, 12, 112, 113, 114)),
        (d, times(10, 11, 12, 13, 14, 114)),
    ] {
        let mut e = events(k, t);
        if let Event::Age { owner, .. } = &mut e[2] {
            owner.marks[0].as_mut().unwrap().point.stamp.at_us =
                t.age.unwrap().observed.stamp.at_us;
        }
        for e in e {
            c.record(&mut p, &s, e).unwrap();
        }
    }
    let v = c.summary(&p).unwrap();
    assert_eq!(v.worst[0][1].unwrap().key, a);
    assert_eq!(v.worst[0][2].unwrap().key, b);
    assert_eq!(v.worst[0][3].unwrap().key, d);
    for r in v.worst[0].iter().flatten() {
        assert_eq!(
            r.bounds,
            derive(Times {
                constructed: r.key.constructed,
                send: Some(r.accepted.span),
                pop: Some(r.pop),
                age: Some(r.age)
            })
            .unwrap()
        );
    }
}
#[test]
fn sustained_capture_8192_capacity_does_not_overwrite_the_first_attempt() {
    let s = settings();
    let r = Recorder::new_campaign(s.clone());
    let Event::Send {
        key, mut attempt, ..
    } = events(key(&s, 3), ordinary())[0]
    else {
        unreachable!()
    };
    for i in 0..=CAPACITY {
        attempt.serial = i as u64 + 1;
        attempt.span.before.stamp.at_us = 20 + i as u64 * 3;
        attempt.span.after.stamp.at_us = 21 + i as u64 * 3;
        let e = Event::Send {
            key,
            attempt,
            outcome: if i == CAPACITY {
                SendOutcome::Accepted
            } else {
                SendOutcome::Full
            },
        };
        assert_eq!(
            r.capture(&s, e),
            if i < CAPACITY {
                Ok(())
            } else {
                Err(CaptureError::Full)
            }
        );
    }
    assert_eq!(r.capture_lost.load(Ordering::Relaxed), 1);
    assert!(r.saturated.load(Ordering::Relaxed));
    assert_eq!(r.drain(), Some(CAPACITY));
    assert_eq!(r.drain(), Some(0));
    let v = r.summary().unwrap();
    assert_eq!(v.events, CAPACITY as u64);
    assert_eq!(v.full_attempts, Some(CAPACITY as u64));
    assert_eq!(v.first_fault, None);
    assert!(r.matched_record(key).is_none());
}
#[test]
fn sustained_capture_disconnect_is_explicit_and_preserves_empty_state() {
    let s = settings();
    let r = Recorder::new_campaign(s.clone());
    let (_tx, rx) = std::sync::mpsc::sync_channel(1);
    *r.capture_rx.lock().unwrap() = rx;
    assert_eq!(
        r.capture(&s, events(key(&s, 3), ordinary())[0]),
        Err(CaptureError::Disconnected)
    );
    assert!(r.capture_disconnected.load(Ordering::Relaxed));
    assert_eq!(r.capture_lost.load(Ordering::Relaxed), 1);
    assert_eq!(r.summary().unwrap().events, 0);
}
#[test]
fn all_cold_locks_are_acquired_before_consuming_and_drain_is_idempotent() {
    for which in 0..3 {
        let s = settings();
        let r = Recorder::new_campaign(s.clone());
        let k = key(&s, 3);
        for e in events(k, ordinary()) {
            r.capture(&s, e).unwrap();
        }
        match which {
            0 => {
                let _g = r.state.lock().unwrap();
                assert_eq!(r.drain(), None);
            }
            1 => {
                let _g = r.capture_rx.lock().unwrap();
                assert_eq!(r.drain(), None);
            }
            _ => {
                let _g = r.campaign.as_ref().unwrap().lock().unwrap();
                assert_eq!(r.drain(), None);
            }
        }
        assert_eq!(r.drain(), Some(3));
        assert_eq!(r.drain(), Some(0));
        assert_eq!(r.summary().unwrap().matched, 1);
        assert_eq!(r.matched_record(k).unwrap().key, k);
    }
}

#[test]
fn reported_and_quality_totals_remain_separate_across_shards() {
    let (s, mut p, mut c) = setup();
    complete(&mut c, &mut p, &s, key(&s, 3));
    for i in 1..=300 {
        let mut k = key(&s, i);
        k.header.data_class = v2_market_observation::DataClass::QualityMetadata;
        k.identity = Identity::Quality {
            assessment: i,
            kind: v2_market_observation::positioning::top_position::quality::TopTraderPositionQualityKind::Stopped,
            request: None,
        };
        complete(&mut c, &mut p, &s, k);
    }
    let v = c.summary(&p).unwrap();
    assert_eq!((v.events, v.matched, v.by_kind), (903, 301, [1, 300]));
    assert_eq!(
        c.matched(&p, key(&s, 3)).unwrap().key.identity,
        key(&s, 3).identity
    );
}
