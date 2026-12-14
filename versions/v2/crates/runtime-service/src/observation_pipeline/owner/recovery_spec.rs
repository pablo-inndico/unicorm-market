use super::*;
use std::panic::{AssertUnwindSafe, catch_unwind};
use v2_market_dataset::read_observation_family;
use v2_market_observation::ObservationAvailability;

#[test]
fn before_and_after_loss_unwind_retains_original_binding_without_duplicate_transfer() {
    for point in [OwnerPoint::BeforeLoss, OwnerPoint::AfterLoss] {
        let (mut state, _audit, root) = fixture("loss-unwind", false);
        state.ingress.record_loss(
            crate::observation_pipeline::ingress::ObservationIngressLoss {
                family: ObservationFamily::ExecutedTrade,
                source_generation: 1,
                provider_sequence: 11,
                event_time_us: 12,
                receive_time_us: 13,
            },
        );
        let interrupted = catch_unwind(AssertUnwindSafe(|| {
            state.drain_losses(&mut |observed| {
                if observed == point {
                    panic!("controlled retained loss transfer unwind");
                }
            })
        }));
        state.recover_panic(
            interrupted.unwrap_err(),
            "controlled retained loss transfer unwind",
        );
        shutdown(&mut state);
        let stored = read_observation_family(
            &root,
            &BaseCaptureRunId::new("loss-unwind").unwrap(),
            state.settings.revision(),
            state.settings.fingerprint(),
            ObservationFamily::ExecutedTrade,
        )
        .unwrap();
        let marker = stored.incomplete.unwrap();
        assert_eq!(
            marker.lost_rows_total, 1,
            "uncertain transfer was retried or known transfer erased"
        );
        assert_eq!(marker.lineage_overflow, 0);
        assert!(state.failures.finish().is_err());
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn partial_audit_unwind_keeps_original_binding_and_never_replays_the_disposition() {
    let (mut state, audit, root) = fixture("audit-unwind", false);
    let row = v2_market_data_binance::HistoricalOpenInterestRow {
        symbol: "BTCUSDT".to_owned(),
        period: "5m".to_owned(),
        open_interest_compatibility_base: 2.5,
        provider_reported_value: 100.0,
        period_end_us: 1_001,
        request_started_us: 1_100,
        received_at_us: 1_201,
        source_revision: 7,
        source_fingerprint: 99,
        sampler_generation: 3,
        request_sequence: 1,
    };
    let (disposition, lineage) =
        crate::observation_pipeline::open_interest_audit::settings_mismatch_from_row(&row).unwrap();
    audit.try_publish_settings_mismatch(disposition, lineage);
    state.current_audit = state.audit.try_next();
    assert!(state.current_audit.as_ref().unwrap().binding.id().is_some());
    let interrupted = catch_unwind(AssertUnwindSafe(|| {
        state
            .open_interest
            .apply_audit_observed(state.current_audit.as_mut().unwrap(), || {
                panic!("controlled audit interruption between disposition and lineage");
            });
    }));
    assert!(state.current_audit.as_ref().unwrap().disposition.is_none());
    assert!(state.current_audit.as_ref().unwrap().lineage.is_some());
    state.recover_panic(
        interrupted.unwrap_err(),
        "controlled partial audit interruption",
    );
    shutdown(&mut state);
    let stored = read_observation_family(
        &root,
        &BaseCaptureRunId::new("audit-unwind").unwrap(),
        state.settings.revision(),
        state.settings.fingerprint(),
        ObservationFamily::HistoricalOpenInterest,
    )
    .unwrap();
    let marker = stored.incomplete.unwrap();
    assert_eq!(marker.settings_mismatch_rows, 1);
    assert_eq!(marker.settings_mismatch_disposition_overflow, 0);
    assert_eq!(
        marker.lost_rows_total, 0,
        "uncertain partial audit cannot be replayed as complete"
    );
    assert!(state.failures.finish().is_err());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn interrupted_reference_timer_marks_its_original_capture_not_an_unrelated_family() {
    let (mut state, _audit, root) = fixture("timer-original", false);
    state.timer_recorder = state.recorder.recorder.take();
    state.timer_active = true;
    state.recover_panic(
        Box::new("controlled reference timer panic"),
        "controlled reference timer panic",
    );
    assert!(!state.timer_active && state.timer_recorder.is_none());
    shutdown(&mut state);
    let reference = read_observation_family(
        &root,
        &BaseCaptureRunId::new("timer-original").unwrap(),
        state.settings.revision(),
        state.settings.fingerprint(),
        ObservationFamily::ReferencePrice,
    )
    .unwrap();
    let trade = read_observation_family(
        &root,
        &BaseCaptureRunId::new("timer-original").unwrap(),
        state.settings.revision(),
        state.settings.fingerprint(),
        ObservationFamily::ExecutedTrade,
    )
    .unwrap();
    assert!(reference.incomplete.is_some());
    assert!(
        trade.incomplete.is_none(),
        "timer-only interruption contaminated another family"
    );
    assert!(state.failures.finish().is_err());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn reference_timer_is_not_replayed_after_loop_panic_and_cleanup_unwind() {
    let (mut state, _audit, root) = fixture("timer-once", false);
    state.last_refresh = Instant::now() - Duration::from_millis(100);
    let mut before = 0;
    let mut after = 0;
    let mut cleanup = 0;
    state.drive(&mut |point| match point {
        OwnerPoint::BeforeTimer => before += 1,
        OwnerPoint::AfterTimer => {
            after += 1;
            panic!("controlled timer result unwind");
        }
        OwnerPoint::BeforeChildJoin if cleanup == 0 => {
            cleanup += 1;
            panic!("controlled timer cleanup unwind");
        }
        _ => {}
    });
    assert_eq!((before, after, cleanup), (1, 1, 1));
    assert!(state.supervisor.is_finished());
    assert!(state.failures.finish().is_err());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn one_whole_wait_deadline_is_diagnostic_and_cannot_manufacture_finished_or_erase_join_failure() {
    let (mut state, _audit, root) = fixture("deadline-once", false);
    let held = state.authority.bind_exact("deadline-once");
    state.shutdown_started = Some(Instant::now() - Duration::from_secs(6));
    for _ in 0..4 {
        assert!(!state.shutdown_step(&mut |_| {}));
        assert!(state.child_result.is_none());
        assert!(!state.supervisor.is_finished());
    }
    assert!(state.deadline_reported);
    held.note_accounting_failed(ObservationFamily::ExecutedTrade);
    drop(held);
    shutdown(&mut state);
    assert!(state.child_result.as_ref().unwrap().is_err());
    let reason = state.failures.finish().unwrap_err();
    assert!(reason.contains("whole-wait diagnostic deadline"));
    assert!(
        reason.contains("failure_events=2;"),
        "deadline was counted repeatedly or child error erased: {reason}"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn failed_owner_never_calls_normal_apply_on_queued_inputs() {
    let (mut state, _audit, root) = fixture("failed-drain", false);
    for sequence in 1..=4 {
        publish_trade(&state, sequence);
    }
    state.recover_panic(
        Box::new("controlled failure before queue drain"),
        "controlled failure before queue drain",
    );
    shutdown(&mut state);
    assert_eq!(state.families[0].observed, 0);
    assert!(
        !state
            .families
            .iter()
            .any(|family| family.availability == ObservationAvailability::Authoritative)
    );
    assert_eq!(
        state
            .ingress
            .snapshot()
            .family(ObservationFamily::ExecutedTrade)
            .iter()
            .map(|family| family.depth)
            .sum::<usize>(),
        0
    );
    assert!(state.failures.finish().is_err());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn secondary_owner_panic_is_retained_once_and_cannot_complete_cleanup() {
    struct Secondary(Arc<AtomicU64>);
    impl Drop for Secondary {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::AcqRel);
        }
    }
    struct Primary(Arc<AtomicU64>);
    impl Drop for Primary {
        fn drop(&mut self) {
            std::panic::panic_any(Secondary(self.0.clone()));
        }
    }
    let (mut state, _audit, root) = fixture("owner-secondary", false);
    let dropped = Arc::new(AtomicU64::new(0));
    state.recover_panic(
        Box::new(Primary(dropped.clone())),
        "controlled primary owner failure",
    );
    assert!(state.failed && state.disposal_failed && state.panic.is_some());
    assert!(!state.shutdown_step(&mut |_| {}));
    assert_eq!(dropped.load(Ordering::Acquire), 0);
    assert!(state.child_result.is_none());
    // Test-only disposal of a known safe opaque fixture. Production does not
    // retry arbitrary secondary Drop or turn that unknown state into success.
    drop(std::mem::ManuallyDrop::into_inner(
        state.panic.take().unwrap(),
    ));
    state.disposal_failed = false;
    assert_eq!(dropped.load(Ordering::Acquire), 1);
    shutdown(&mut state);
    assert!(
        state
            .failures
            .finish()
            .unwrap_err()
            .contains("controlled primary owner failure")
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn blocked_owner_panic_disposal_stops_admission_before_drop_and_does_not_block_another_owner() {
    super::blocked_fixture_spec::normal_wrapper();
}

#[test]
fn whole_wait_deadline_also_covers_the_initial_ordinary_drain() {
    let (mut state, _audit, root) = fixture("deadline-initial-drain", false);
    publish_trade(&state, 1);
    state.running.store(false, Ordering::Release);
    state.shutdown_started = Some(Instant::now() - Duration::from_secs(6));
    let interrupted = catch_unwind(AssertUnwindSafe(|| {
        state.run(&mut |point| {
            if point == OwnerPoint::BeforeOrdinary {
                panic!("controlled observation during initial drain");
            }
        })
    }));
    let reported_during_initial_drain = state.deadline_reported;
    state.recover_panic(
        interrupted.unwrap_err(),
        "controlled initial drain observation",
    );
    shutdown(&mut state);
    let reason = state.failures.finish().unwrap_err();
    fs::remove_dir_all(root).unwrap();
    assert!(
        reported_during_initial_drain,
        "five-second deadline ignored the initial ordinary/audit drain"
    );
    assert!(reason.contains("whole-wait diagnostic deadline"));
}

#[test]
fn historical_and_rejected_inputs_preserve_the_original_skip_publication_branch() {
    use crate::observation_pipeline::{
        mapper::ObservationWorkItem, open_interest_audit::CaptureBinding,
    };
    use v2_market_observation::{ObservationPayload, TradeSide};
    for case in ["history", "rejected-rpi", "rejected-family"] {
        let (mut state, _audit, root) = fixture("skip-publication", false);
        let row = v2_market_data_binance::HistoricalOpenInterestRow {
            symbol: "BTCUSDT".to_owned(),
            period: "5m".to_owned(),
            open_interest_compatibility_base: 2.5,
            provider_reported_value: 100.0,
            period_end_us: 1_001,
            request_started_us: 1_100,
            received_at_us: 1_201,
            source_revision: state.settings.revision(),
            source_fingerprint: state.settings.fingerprint(),
            sampler_generation: 1,
            request_sequence: 1,
        };
        let mut observation =
            crate::observation_pipeline::open_interest_source::map_historical_open_interest(
                &row,
                &state.settings,
            )
            .unwrap();
        if case != "history" {
            observation.header.family = ObservationFamily::ExecutedTrade;
            observation.header.data_class = v2_market_observation::DataClass::DirectMarketEvent;
            observation.header.sample.source.route =
                v2_market_observation::SourceRoute::FuturesPublicTrade;
            observation.payload = if case == "rejected-rpi" {
                ObservationPayload::ExecutedTradeRpi {
                    side: TradeSide::Buy,
                    buyer_is_maker: false,
                    price: 100.0,
                    total_quantity: 1.0,
                    non_rpi_quantity: Some(2.0),
                }
            } else {
                state.families[0].generation = 2;
                ObservationPayload::ExecutedTrade {
                    side: TradeSide::Buy,
                    price: 100.0,
                    total_quantity: 1.0,
                }
            };
        }
        assert_eq!(
            state.ingress.try_publish(ObservationWorkItem {
                point: Default::default(),
                observation,
                settings: state.settings.clone(),
                admitted_at_us: 1,
                capture_binding: CaptureBinding::unbound(),
            }),
            IngressOutcome::Accepted
        );
        state.last_publish = Instant::now() - Duration::from_millis(100);
        let cache = state.cache.clone();
        let mut turns = 0;
        let stopped = cache.with_write_lock(|| {
            catch_unwind(AssertUnwindSafe(|| {
                state.run(&mut |point| {
                    if point == OwnerPoint::LoopStart {
                        turns += 1;
                        if turns == 2 {
                            panic!("controlled stop before next idle publication");
                        }
                    }
                })
            }))
        });
        let attempts_before_recovery = state.publication_attempts;
        state.recover_panic(
            stopped.unwrap_err(),
            "controlled publication-order observation",
        );
        shutdown(&mut state);
        assert!(state.failures.finish().is_err());
        fs::remove_dir_all(root).unwrap();
        assert_eq!(
            attempts_before_recovery, 1,
            "{case} unexpectedly reached trailing publication"
        );
    }
}
