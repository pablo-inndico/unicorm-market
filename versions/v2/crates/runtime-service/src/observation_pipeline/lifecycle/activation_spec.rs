use super::*;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use v2_runtime_core::{SettingsCandidate, SettingsPort};

fn commit(pipeline: &ObservationPipeline, settings: &SharedSettingsSnapshot) -> InstallOutcome {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let outcome = pipeline.install_settings(settings.clone());
        if !matches!(outcome, InstallOutcome::Rejected) {
            return outcome;
        }
        assert!(
            Instant::now() < deadline,
            "exclusive installation did not commit"
        );
        std::thread::yield_now();
    }
}

fn activate(pipeline: &ObservationPipeline, settings: &SharedSettingsSnapshot) {
    let deadline = Instant::now() + Duration::from_secs(2);
    while !matches!(commit(pipeline, settings), InstallOutcome::Active) {
        assert!(Instant::now() < deadline, "latest payload did not activate");
        std::thread::yield_now();
    }
}

fn settings(port: &SettingsPort, leverage: f64) -> SharedSettingsSnapshot {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.operator_appendix_enabled = true;
    candidate.leverage = leverage;
    port.apply(candidate).unwrap()
}

#[test]
fn pending_replacements_are_latest_metadata_only_and_disable_needs_no_payload_permission() {
    let port = SettingsPort::new();
    let a = settings(&port, 1.0);
    let pipeline = ObservationPipeline::new();
    activate(&pipeline, &a);
    let source_a = pipeline.active_ingress_for_test();
    let completed_a = pipeline.active_completion();
    let joined_a = pipeline.active_owner_joined_for_test();
    let b = settings(&port, 2.0);
    assert!(matches!(commit(&pipeline, &b), InstallOutcome::Pending));
    let c = settings(&port, 3.0);
    assert!(matches!(commit(&pipeline, &c), InstallOutcome::Pending));
    {
        let current = pipeline.active.read().unwrap();
        let plan = current.as_ref().unwrap();
        assert!(Arc::ptr_eq(&plan.settings, &c));
        assert!(plan.active.is_none());
        assert_ne!(plan.gap_mask & enabled_mask(&c), 0);
    }
    assert!(matches!(
        pipeline.try_operator_appendix(),
        super::super::ObservationAppendixRead::Delayed
    ));
    let disabled = port.apply(SettingsCandidate::minimal("BTCUSDT")).unwrap();
    assert!(matches!(
        commit(&pipeline, &disabled),
        InstallOutcome::Disabled
    ));
    let deadline = Instant::now() + Duration::from_secs(2);
    while !joined_a() {
        assert!(Instant::now() < deadline, "A did not actually join");
        std::thread::yield_now();
    }
    assert!(
        !completed_a.finished(),
        "source A still owns the actual allocation"
    );
    assert!(pipeline.payload_gate.try_acquire().is_none());
    drop(source_a);
    while !completed_a.finished() {
        assert!(
            Instant::now() < deadline,
            "source destruction was not acknowledged"
        );
        std::thread::yield_now();
    }
    let current = pipeline.active.read().unwrap();
    assert!(Arc::ptr_eq(&current.as_ref().unwrap().settings, &disabled));
    assert!(current.as_ref().unwrap().active.is_none());
}

#[test]
fn current_failure_in_writing_state_revokes_appendix_before_opaque_disposal() {
    let port = SettingsPort::new();
    let a = settings(&port, 1.0);
    let pipeline = ObservationPipeline::new();
    activate(&pipeline, &a);
    let completion = pipeline.active_completion();
    let entered = Arc::new(AtomicBool::new(false));
    let release = Arc::new(AtomicBool::new(false));
    let peer_entered = entered.clone();
    let peer_release = release.clone();
    let writer = std::thread::spawn(move || {
        completion.failure().record_observed(
            BoundedFailure::new("controlled in-flight failure"),
            || {
                peer_entered.store(true, Ordering::Release);
                while !peer_release.load(Ordering::Acquire) {
                    std::thread::yield_now();
                }
            },
        );
    });
    // Always release/join before assertions, including a failed observation.
    let deadline = Instant::now() + Duration::from_secs(2);
    while !entered.load(Ordering::Acquire) && Instant::now() < deadline {
        std::thread::yield_now();
    }
    let signalled = entered.load(Ordering::Acquire);
    let delayed = matches!(
        pipeline.try_operator_appendix(),
        super::super::ObservationAppendixRead::Delayed
    );
    release.store(true, Ordering::Release);
    writer.join().unwrap();
    assert!(signalled);
    assert!(delayed, "Writing is not a healthy absence of failure");
    let disabled = port.apply(SettingsCandidate::minimal("BTCUSDT")).unwrap();
    commit(&pipeline, &disabled);
}

#[test]
fn exclusive_install_rejection_does_not_mutate_latest_settings_or_targets() {
    let port = SettingsPort::new();
    let a = settings(&port, 1.0);
    let b = settings(&port, 2.0);
    let pipeline = ObservationPipeline::new();
    activate(&pipeline, &a);
    let current = pipeline.active.read().unwrap();
    let original = current.as_ref().unwrap().active.as_ref().unwrap().epoch;
    assert!(matches!(
        pipeline.install_settings(b),
        InstallOutcome::Rejected
    ));
    assert!(Arc::ptr_eq(&current.as_ref().unwrap().settings, &a));
    assert_eq!(
        current.as_ref().unwrap().active.as_ref().unwrap().epoch,
        original
    );
}

#[test]
#[cfg(not(unix))]
fn native_joins_do_not_release_a_payload_whose_actual_final_destructor_is_still_running() {
    let port = SettingsPort::new();
    let a = settings(&port, 1.0);
    let b = settings(&port, 2.0);
    let pipeline = ObservationPipeline::new();
    activate(&pipeline, &a);
    let source = pipeline.active_ingress_for_test();
    let completion = pipeline.active_completion();
    let joined = pipeline.active_owner_joined_for_test();
    let entered = Arc::new(AtomicBool::new(false));
    let release = Arc::new(AtomicBool::new(false));
    source.observe_final_drop_for_test(entered.clone(), release.clone());
    assert!(matches!(commit(&pipeline, &b), InstallOutcome::Pending));
    let deadline = Instant::now() + Duration::from_secs(2);
    while !joined() {
        assert!(
            Instant::now() < deadline,
            "actual owner and child joins did not finish"
        );
        std::thread::yield_now();
    }
    let dropper = std::thread::spawn(move || drop(source));
    struct Release {
        signal: Arc<AtomicBool>,
        dropper: Option<std::thread::JoinHandle<()>>,
    }
    impl Drop for Release {
        fn drop(&mut self) {
            self.signal.store(true, Ordering::Release);
            if let Some(dropper) = self.dropper.take() {
                let _ = dropper.join();
            }
        }
    }
    let cleanup = Release {
        signal: release,
        dropper: Some(dropper),
    };
    while !entered.load(Ordering::Acquire) {
        assert!(
            Instant::now() < deadline,
            "real final source Drop was not entered"
        );
        std::thread::yield_now();
    }
    for _ in 0..4 {
        assert!(matches!(commit(&pipeline, &b), InstallOutcome::Pending));
        assert!(!completion.finished());
        assert!(
            pipeline
                .active
                .read()
                .unwrap()
                .as_ref()
                .unwrap()
                .active
                .is_none()
        );
    }
    drop(cleanup);
    activate(&pipeline, &b);
    assert!(completion.finished());
    let current = pipeline.active.read().unwrap();
    assert!(Arc::ptr_eq(&current.as_ref().unwrap().settings, &b));
    assert!(current.as_ref().unwrap().active.is_some());
}

#[cfg(unix)]
#[test]
fn native_joins_do_not_release_a_payload_whose_actual_final_destructor_is_still_running() {
    final_drop_custody::wrapper();
}

#[cfg(unix)]
mod final_drop_custody {
    use super::*;
    use crate::observation_pipeline::{
        ingress::ObservationIngress, reference_source::plan::ReferenceFamily,
    };
    use std::{
        any::Any,
        mem::ManuallyDrop,
        panic::{AssertUnwindSafe, catch_unwind},
        sync::Mutex,
        thread::JoinHandle,
    };
    const CHILD: &str =
        "observation_pipeline::lifecycle::activation_spec::final_drop_custody::owned_child";
    const SOURCE_ACKS: u8 = 0x06;
    pub(super) fn wrapper() {
        crate::observation_pipeline_spec::diagnostic_unit_child(CHILD, || {
            panic!("parent must not execute final-drop fixture")
        });
    }
    #[test]
    #[ignore = "only executed by its owned exact ordinary wrapper"]
    fn owned_child() {
        crate::observation_pipeline_spec::diagnostic_unit_child(CHILD, run);
    }

    struct Custody {
        source: Arc<Mutex<Option<ObservationIngress>>>,
        release: Arc<AtomicBool>,
        dropper: Option<JoinHandle<()>>,
        joined: Option<bool>,
        join_panic: Option<ManuallyDrop<Box<dyn Any + Send>>>,
    }
    impl Custody {
        fn dropper_join_evidence(&self) -> Option<bool> {
            self.joined
        }
        fn finish(&mut self) -> bool {
            self.release.store(true, Ordering::Release);
            let source = { self.source.lock().unwrap_or_else(|p| p.into_inner()).take() };
            drop(source); // Potentially final disposal is outside the slot guard.
            if let Some(dropper) = self.dropper.take() {
                match dropper.join() {
                    Ok(()) => self.joined = Some(true),
                    Err(payload) => {
                        self.joined = Some(false);
                        self.join_panic = Some(ManuallyDrop::new(payload));
                    }
                }
            }
            self.join_panic.is_none()
        }
        fn spawn(&mut self) {
            let source = self.source.clone();
            // A failed spawn drops only this slot alias, never its owned source.
            self.dropper = Some(
                std::thread::Builder::new()
                    .name("v2-final-source-drop".into())
                    .spawn(move || {
                        let owned = { source.lock().unwrap_or_else(|p| p.into_inner()).take() };
                        drop(owned);
                    })
                    .expect("final source dropper spawn failed"),
            );
            self.joined = Some(false);
        }
    }
    impl Drop for Custody {
        fn drop(&mut self) {
            let cleanup = catch_unwind(AssertUnwindSafe(|| self.finish()));
            if !matches!(&cleanup, Ok(true)) {
                let retained = ManuallyDrop::new(cleanup);
                loop {
                    std::hint::black_box((&self, &retained));
                    std::thread::park();
                }
            }
        }
    }
    fn run() {
        let port = SettingsPort::new();
        let a = settings(&port, 1.0);
        let b = settings(&port, 2.0);
        let pipeline = ObservationPipeline::new();
        activate(&pipeline, &a);
        let setup_deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let _ = pipeline.install_settings(a.clone());
            if pipeline.active.read().unwrap().as_ref().is_some_and(|p| {
                Arc::ptr_eq(&p.settings, &a) && p.acknowledgements & SOURCE_ACKS == SOURCE_ACKS
            }) {
                break;
            }
            assert!(
                Instant::now() < setup_deadline,
                "A source publication did not acknowledge"
            );
            std::thread::yield_now();
        }
        let completion = pipeline.active_completion();
        let joined = pipeline.active_owner_joined_for_test();
        let entered = Arc::new(AtomicBool::new(false));
        let mut custody = Custody {
            source: Arc::new(Mutex::new(Some(pipeline.active_ingress_for_test()))),
            release: Arc::new(AtomicBool::new(false)),
            dropper: None,
            joined: None,
            join_panic: None,
        };
        let proof = catch_unwind(AssertUnwindSafe(|| {
            custody
                .source
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .observe_final_drop_for_test(entered.clone(), custody.release.clone());
            pipeline.reference_supervisor.test_with_mailbox_locked(
                ReferenceFamily::FundingPolicy,
                || {
                    assert!(matches!(commit(&pipeline, &b), InstallOutcome::Pending));
                    let current = pipeline.active.read().unwrap();
                    let p = current.as_ref().unwrap();
                    assert!(Arc::ptr_eq(&p.settings, &b) && p.acknowledgements & 2 == 0);
                    eprintln!(
                        "FINAL_DROP_CUSTODY forced_reference_refusal=true ack_mask={}",
                        p.acknowledgements
                    );
                },
            );
            let deadline = Instant::now() + Duration::from_secs(2);
            let acknowledged = loop {
                // Keep the explicit source while publication can synchronously
                // drop replaced owning plans. Already-ready joins still need
                // this SAME-Arc maintenance turn before source handoff.
                assert!(matches!(
                    pipeline.install_settings(b.clone()),
                    InstallOutcome::Pending | InstallOutcome::Rejected
                ));
                let ack = pipeline
                    .active
                    .read()
                    .unwrap()
                    .as_ref()
                    .filter(|p| Arc::ptr_eq(&p.settings, &b))
                    .map_or(0, |p| p.acknowledgements);
                if joined() && ack & SOURCE_ACKS == SOURCE_ACKS {
                    break ack;
                }
                assert!(
                    Instant::now() < deadline,
                    "actual owner and child joins did not finish"
                );
                std::thread::yield_now();
            };
            assert!(custody.source.lock().unwrap().is_some());
            assert!(!entered.load(Ordering::Acquire));
            eprintln!(
                "FINAL_DROP_CUSTODY joins=true source_ack_mask={acknowledged} explicit_source_retained=true"
            );
            custody.spawn();
            while !entered.load(Ordering::Acquire) {
                assert!(
                    Instant::now() < deadline,
                    "real final source Drop was not entered"
                );
                std::thread::yield_now();
            }
            for _ in 0..4 {
                assert!(matches!(commit(&pipeline, &b), InstallOutcome::Pending));
                assert!(!completion.finished());
                assert!(
                    pipeline
                        .active
                        .read()
                        .unwrap()
                        .as_ref()
                        .unwrap()
                        .active
                        .is_none()
                );
            }
        }));
        let cleanup = catch_unwind(AssertUnwindSafe(|| custody.finish()));
        if !matches!(&cleanup, Ok(true)) {
            loop {
                std::hint::black_box((&proof, &cleanup, &custody, &pipeline));
                std::thread::park();
            }
        }
        eprintln!(
            "FINAL_DROP_CUSTODY released=true actual_dropper_joined={:?} original_proof_ok={}",
            custody.dropper_join_evidence(),
            proof.is_ok()
        );
        if let Err(payload) = proof {
            std::panic::resume_unwind(payload);
        }
        activate(&pipeline, &b);
        assert!(completion.finished());
        let current = pipeline.active.read().unwrap();
        assert!(Arc::ptr_eq(&current.as_ref().unwrap().settings, &b));
        assert!(current.as_ref().unwrap().active.is_some());
    }
    #[test]
    fn cleanup_without_spawn_never_claims_an_actual_dropper_join() {
        let mut custody = Custody {
            source: Arc::new(Mutex::new(None)),
            release: Arc::new(AtomicBool::new(false)),
            dropper: None,
            joined: None,
            join_panic: None,
        };
        let finished = custody.finish();
        let evidence = custody.dropper_join_evidence();
        assert!(finished && custody.release.load(Ordering::Acquire));
        assert_eq!(
            evidence, None,
            "cleanup with no native thread reported an actual join"
        );
    }
}
