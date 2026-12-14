//! Synthetic clock values; one joined thread supplies an opaque owner ID only.
use super::*;
use std::{sync::OnceLock, thread::ThreadId};
pub(super) fn producer() -> ThreadId {
    std::thread::current().id()
}
pub(super) fn owner() -> ThreadId {
    static ID: OnceLock<ThreadId> = OnceLock::new();
    *ID.get_or_init(|| {
        std::thread::spawn(|| std::thread::current().id())
            .join()
            .unwrap()
    })
}
pub(super) fn stamp(at_us: u64) -> Stamp {
    Stamp {
        at_us,
        domain: ClockDomain::MapperMonotonic,
    }
}
pub(super) fn point(at_us: u64, cpu_us: u64, thread: ThreadId) -> Point {
    Point {
        stamp: stamp(at_us),
        cpu_us: Some(cpu_us),
        thread: Some(thread),
    }
}
pub(super) fn times(c: u64, s0: u64, s1: u64, p0: u64, p1: u64, q: u64) -> Times {
    Times {
        constructed: stamp(c),
        send: Some(Bracket {
            before: point(s0, 10, producer()),
            after: point(s1, 20, producer()),
        }),
        pop: Some(Bracket {
            before: point(p0, 100, owner()),
            after: point(p1, 110, owner()),
        }),
        age: Some(Age {
            observed: point(q, 120, owner()),
            literal_us: q - c,
        }),
    }
}
pub(super) fn ordinary() -> Times {
    times(10, 20, 22, 25, 27, 30)
}
pub(super) fn range(actual: Range, lower: u64, upper: u64) {
    assert_eq!(
        actual,
        Range {
            lower_us: lower,
            upper_us: upper
        }
    );
}

pub(super) use super::super::body_owner::Identity;
pub(super) use v2_runtime_core::{SettingsCandidate, SettingsPort, SharedSettingsSnapshot};
pub(super) fn settings() -> SharedSettingsSnapshot {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.top_trader_position_ratio_sampler = true;
    SettingsPort::new().apply(c).unwrap()
}
pub(super) fn key(s: &SharedSettingsSnapshot, request: u64) -> Key {
    use v2_market_observation::*;
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::TopTraderPositionRatio,
        IdentityProvenance::PayloadVerified,
        1,
        s.revision(),
        s.fingerprint(),
    );
    Key {
        header: ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::TopTraderPositionRatio,
            ProviderSampleIdentity::new(source, 0, 100, 110).unwrap(),
            [],
        ),
        identity: Identity::Reported {
            request,
            period_end_us: 100,
        },
        constructed: stamp(10),
    }
}
pub(super) fn history() -> OwnerHistory {
    let mut h = OwnerHistory {
        total: 1,
        ..OwnerHistory::default()
    };
    h.marks[0] = Some(OwnerMark {
        activity: Activity::BeforeOrdinary,
        point: point(29, 119, owner()),
    });
    h
}
pub(super) fn events(k: Key, t: Times) -> [Event; 3] {
    [
        Event::Send {
            key: k,
            attempt: Attempt {
                serial: 1,
                span: t.send.unwrap(),
            },
            outcome: SendOutcome::Accepted,
        },
        Event::Pop {
            key: k,
            span: t.pop.unwrap(),
        },
        Event::Age {
            key: k,
            value: t.age.unwrap(),
            owner: history(),
        },
    ]
}
pub(super) fn complete(st: &mut State, s: &SharedSettingsSnapshot, k: Key, t: Times) {
    for event in events(k, t) {
        st.record(s, event).unwrap();
    }
}

#[cfg(test)]
mod edge_spec {
    use super::*;
    #[test]
    fn fixed_capacity_refuses_new_keys_without_eviction_or_waiting() {
        let s = settings();
        let mut st = State::new(s.clone());
        for request in 1..=FLOW_CAPACITY as u64 {
            st.record(&s, events(key(&s, request), ordinary())[0])
                .unwrap();
        }
        assert_eq!(
            st.record(&s, events(key(&s, 257), ordinary())[0]),
            Err(FlowFault::Capacity)
        );
        assert_eq!(st.view().occupied, 256);
    }
    #[test]
    fn callback_counter_overflow_is_explicit_and_does_not_wrap() {
        let s = settings();
        let mut st = State::new(s.clone());
        st.events = u64::MAX;
        assert_eq!(
            st.record(&s, events(key(&s, 11), ordinary())[0]),
            Err(FlowFault::Overflow)
        );
        assert_eq!(st.events, u64::MAX);
        assert_eq!(st.view().occupied, 0);
    }
    #[test]
    fn rejected_send_is_explicit_and_cannot_be_confused_with_a_match() {
        let s = settings();
        let mut st = State::new(s.clone());
        for (request, outcome) in [
            (11, SendOutcome::Disconnected),
            (12, SendOutcome::Unavailable),
        ] {
            st.record(
                &s,
                Event::Send {
                    key: key(&s, request),
                    attempt: Attempt {
                        serial: 1,
                        span: ordinary().send.unwrap(),
                    },
                    outcome,
                },
            )
            .unwrap();
        }
        assert_eq!(
            (st.view().rejected, st.view().matched, st.view().pending),
            (2, 0, 0)
        );
    }
    #[test]
    fn empty_state_retains_the_full_arc_and_fixed_memory_without_claiming_data() {
        let s = settings();
        let st = State::new(s.clone());
        assert!(std::sync::Arc::ptr_eq(&st.settings, &s));
        assert_eq!((st.view().occupied, st.view().matched), (0, 0));
        assert!(st.view().worst.iter().flatten().all(Option::is_none));
        assert!(std::mem::size_of::<State>() < 1024 * 1024);
        assert!(std::mem::size_of::<Summary>() < 32768);
    }

    #[test]
    fn regression_repeated_rejected_attempt_is_not_a_new_transfer() {
        for outcome in [SendOutcome::Disconnected, SendOutcome::Unavailable] {
            let s = settings();
            let mut st = State::new(s.clone());
            let k = key(&s, 11);
            let event = Event::Send {
                key: k,
                attempt: Attempt {
                    serial: 1,
                    span: ordinary().send.unwrap(),
                },
                outcome,
            };
            st.record(&s, event).unwrap();
            assert_eq!(st.record(&s, event), Err(FlowFault::Duplicate));
            assert_eq!(st.view().matched, 0);
        }
    }
    #[test]
    fn regression_rejected_serial_cannot_be_reclassified_as_accepted() {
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
                outcome: SendOutcome::Unavailable,
            },
        )
        .unwrap();
        assert_eq!(
            st.record(&s, events(k, ordinary())[0]),
            Err(FlowFault::Duplicate)
        );
        assert!(st.matched(k).is_none());
    }
    #[test]
    fn regression_accepted_retry_cannot_start_before_the_failed_attempt_ended() {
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
        let early = times(10, 11, 12, 13, 14, 30);
        assert_eq!(
            st.record(
                &s,
                Event::Send {
                    key: k,
                    attempt: Attempt {
                        serial: 2,
                        span: early.send.unwrap()
                    },
                    outcome: SendOutcome::Accepted
                }
            ),
            Err(FlowFault::Geometry(Fault::ClockOrder))
        );
        assert!(st.matched(k).is_none());
    }
}
