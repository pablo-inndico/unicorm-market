//! Same-key callback arrival and explicit incomplete/failure proofs.
use super::spec_fixture::*;
use super::*;
#[test]
fn unreported_provider_sequence_never_aliases_distinct_reported_requests() {
    let s = settings();
    let mut st = State::new(s.clone());
    let a = key(&s, 11);
    let b = key(&s, 12);
    complete(&mut st, &s, a, ordinary());
    complete(&mut st, &s, b, ordinary());
    assert_eq!(st.view().matched, 2);
    assert_eq!(st.matched(a).unwrap().key.identity, a.identity);
    assert_eq!(
        st.matched(b).unwrap().key.header.sample.provider_sequence,
        0
    );
}
#[test]
fn quality_assessment_is_distinct_from_an_equal_reported_request_number() {
    let s = settings();
    let mut st = State::new(s.clone());
    let a = key(&s, 11);
    let mut b = a;
    b.header.data_class = v2_market_observation::DataClass::QualityMetadata;
    b.identity=Identity::Quality{assessment:11,kind:v2_market_observation::positioning::top_position::quality::TopTraderPositionQualityKind::Healthy,request:Some(11)};
    complete(&mut st, &s, a, ordinary());
    complete(&mut st, &s, b, ordinary());
    assert_eq!(st.view().by_kind, [1, 1]);
}
#[test]
fn all_six_send_pop_age_callback_arrival_orders_match_the_actual_brackets() {
    for order in [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ] {
        let s = settings();
        let mut st = State::new(s.clone());
        let k = key(&s, 11);
        let t = times(10, 11, 30, 8, 15, 20);
        let mut e = events(k, t);
        e[2] = Event::Age {
            key: k,
            value: t.age.unwrap(),
            owner: OwnerHistory::default(),
        };
        for (n, i) in order.into_iter().enumerate() {
            st.record(&s, e[i]).unwrap();
            assert_eq!(st.view().matched, usize::from(n == 2));
        }
        assert_eq!(st.matched(k).unwrap().accepted.span, t.send.unwrap());
    }
}
#[test]
fn owner_window_is_captured_at_age_not_replaced_by_future_send_return_context() {
    let s = settings();
    let mut st = State::new(s.clone());
    let k = key(&s, 11);
    let e = events(k, ordinary());
    st.record(&s, e[2]).unwrap();
    let mut later = history();
    later.marks[0].as_mut().unwrap().point.stamp.at_us = 300;
    st.record(&s, e[1]).unwrap();
    st.record(&s, e[0]).unwrap();
    assert_eq!(st.matched(k).unwrap().owner, history());
    assert_ne!(st.matched(k).unwrap().owner, later);
}
#[test]
fn a_full_attempt_never_becomes_the_successful_send_of_a_pop() {
    let s = settings();
    let mut st = State::new(s.clone());
    let k = key(&s, 11);
    let e = events(k, ordinary());
    let full = Event::Send {
        key: k,
        attempt: Attempt {
            serial: 1,
            span: ordinary().send.unwrap(),
        },
        outcome: SendOutcome::Full,
    };
    st.record(&s, full).unwrap();
    st.record(&s, e[1]).unwrap();
    st.record(&s, e[2]).unwrap();
    assert_eq!(
        (
            st.view().matched,
            st.view().pending,
            st.view().full_attempts
        ),
        (0, 1, Some(1))
    );
    assert_eq!(st.record(&s, full), Err(FlowFault::Duplicate));
}
#[test]
fn accepted_retry_keeps_original_construction_and_failed_attempt_count() {
    let s = settings();
    let mut st = State::new(s.clone());
    let k = key(&s, 11);
    st.record(
        &s,
        Event::Send {
            key: k,
            attempt: Attempt {
                serial: 1,
                span: ordinary().send.unwrap(),
            },
            outcome: SendOutcome::Full,
        },
    )
    .unwrap();
    let t = times(10, 110, 112, 113, 114, 115);
    let mut e = events(k, t);
    e[0] = Event::Send {
        key: k,
        attempt: Attempt {
            serial: 2,
            span: t.send.unwrap(),
        },
        outcome: SendOutcome::Accepted,
    };
    for event in e {
        st.record(&s, event).unwrap();
    }
    let r = st.matched(k).unwrap();
    assert_eq!(
        (r.key.constructed.at_us, r.full_attempts, r.accepted.serial),
        (10, 1, 2)
    );
    range(r.bounds.producer_held, 100, 102);
}
#[test]
fn a_different_source_generation_is_not_the_same_flow() {
    let s = settings();
    let mut st = State::new(s.clone());
    let a = key(&s, 11);
    let mut b = a;
    b.header.sample.source.source_generation = 2;
    complete(&mut st, &s, a, ordinary());
    complete(&mut st, &s, b, ordinary());
    assert_eq!(st.view().matched, 2);
}
#[test]
fn equal_settings_in_a_different_arc_cannot_supply_the_record_context() {
    let s = settings();
    let other = settings();
    let mut st = State::new(s.clone());
    assert_eq!(s.fingerprint(), other.fingerprint());
    assert_eq!(
        st.record(&other, events(key(&s, 11), ordinary())[0]),
        Err(FlowFault::Settings)
    );
    assert_eq!(st.view().occupied, 0);
    assert_eq!(st.view().first_fault, Some(FlowFault::Settings));
}
#[test]
fn literal_clock_fault_never_yields_a_certified_join() {
    let s = settings();
    let mut st = State::new(s.clone());
    let k = key(&s, 11);
    let e = events(k, ordinary());
    st.record(&s, e[0]).unwrap();
    st.record(&s, e[1]).unwrap();
    let mut bad = ordinary().age.unwrap();
    bad.literal_us = 19;
    assert_eq!(
        st.record(
            &s,
            Event::Age {
                key: k,
                value: bad,
                owner: history()
            }
        ),
        Err(FlowFault::Geometry(Fault::LiteralAge))
    );
    assert!(st.matched(k).is_none());
}
#[test]
fn duplicate_callbacks_revoke_the_ambiguous_flow_without_reusing_old_maxima() {
    let s = settings();
    let mut st = State::new(s.clone());
    let k = key(&s, 11);
    complete(&mut st, &s, k, ordinary());
    assert_eq!(
        st.record(&s, events(k, ordinary())[1]),
        Err(FlowFault::Duplicate)
    );
    assert!(st.matched(k).is_none());
    assert_eq!(st.view().matched, 0);
    assert!(st.view().worst.iter().flatten().all(Option::is_none));
}
#[test]
fn partial_callbacks_remain_pending_with_no_fabricated_zero_bounds() {
    let s = settings();
    let mut st = State::new(s.clone());
    let k = key(&s, 11);
    st.record(&s, events(k, ordinary())[2]).unwrap();
    assert_eq!((st.view().pending, st.view().matched), (1, 0));
    assert!(st.matched(k).is_none());
    assert_eq!(
        st.view().observed_age_max,
        Some((k, ordinary().age.unwrap()))
    );
}
#[test]
fn maxima_keep_each_original_key_and_complete_time_record() {
    let s = settings();
    let mut st = State::new(s.clone());
    let a = key(&s, 11);
    let b = key(&s, 12);
    complete(&mut st, &s, a, times(10, 110, 112, 113, 114, 115));
    complete(&mut st, &s, b, times(10, 11, 12, 110, 112, 113));
    assert_eq!(st.view().worst[0][1].unwrap().key, a);
    assert_eq!(st.view().worst[0][2].unwrap().key, b);
    assert_eq!(
        st.view().worst[0][1]
            .unwrap()
            .accepted
            .span
            .before
            .stamp
            .at_us,
        110
    );
}
#[test]
fn family_or_settings_provenance_mismatch_cannot_enter_the_flow_table() {
    let s = settings();
    let mut st = State::new(s.clone());
    let mut k = key(&s, 11);
    k.header.family = v2_market_observation::ObservationFamily::ExecutedTrade;
    assert_eq!(
        st.record(&s, events(k, ordinary())[0]),
        Err(FlowFault::Identity)
    );
    let mut k = key(&s, 11);
    k.header.sample.source.settings_fingerprint ^= 1;
    assert_eq!(
        st.record(&s, events(k, ordinary())[0]),
        Err(FlowFault::Identity)
    );
    assert_eq!(st.view().occupied, 0);
}
#[test]
fn missing_cpu_keeps_wall_evidence_separate_from_fully_observed_cpu() {
    let s = settings();
    let mut st = State::new(s.clone());
    let k = key(&s, 11);
    let mut t = ordinary();
    t.send.as_mut().unwrap().after.cpu_us = None;
    complete(&mut st, &s, k, t);
    assert_eq!((st.view().matched, st.view().cpu_complete), (1, 0));
    assert!(st.matched(k).unwrap().bounds.missing_cpu);
}
#[test]
fn owner_events_from_after_age_cannot_be_used_as_preceding_activity() {
    let s = settings();
    let mut st = State::new(s.clone());
    let k = key(&s, 11);
    let e = events(k, ordinary());
    st.record(&s, e[0]).unwrap();
    st.record(&s, e[1]).unwrap();
    let mut h = history();
    h.marks[0].as_mut().unwrap().point.stamp.at_us = 31;
    assert_eq!(
        st.record(
            &s,
            Event::Age {
                key: k,
                value: ordinary().age.unwrap(),
                owner: h
            }
        ),
        Err(FlowFault::OwnerWindow)
    );
    assert!(st.matched(k).is_none());
}
