use super::*;
use crate::observation_pipeline::reference_source::plan::ReferenceFamily;
use std::time::{Duration, Instant};
use v2_runtime_core::{SettingsCandidate, SettingsPort};

const REFERENCE_ACK: u8 = 0x02;

#[test]
fn deferred_disable_ack_requires_maintenance_before_actual_payload_release() {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    let a = port.apply(candidate).unwrap();
    let pipeline = ObservationPipeline::new();
    let startup_deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let _ = pipeline.install_settings(a.clone());
        let ready = pipeline.active.try_read().is_ok_and(|current| {
            current.as_ref().is_some_and(|plan| {
                Arc::ptr_eq(&plan.settings, &a)
                    && plan.active.is_some()
                    && plan.acknowledgements & REFERENCE_ACK != 0
            })
        });
        if ready {
            break;
        }
        assert!(
            Instant::now() < startup_deadline,
            "A was not active with an accepted reference plan"
        );
        std::thread::yield_now();
    }
    let ingress = pipeline.active_ingress_for_test();
    let released = ingress.release_probe();
    let completion = pipeline.active_completion();
    let joined = pipeline.active_owner_joined_for_test();
    let disabled = port.apply(SettingsCandidate::minimal("BTCUSDT")).unwrap();
    pipeline
        .reference_supervisor
        .test_with_mailbox_locked(ReferenceFamily::FundingPolicy, || {
            assert!(matches!(
                pipeline.install_settings(disabled.clone()),
                InstallOutcome::Disabled
            ));
            let current = pipeline.active.read().unwrap();
            let plan = current.as_ref().unwrap();
            assert!(Arc::ptr_eq(&plan.settings, &disabled));
            assert!(plan.active.is_none());
            assert_eq!(
                plan.acknowledgements & REFERENCE_ACK,
                0,
                "contended publication cannot acknowledge either lane"
            );
        });
    // One unchanged shared deadline covers join AND destruction/completion.
    let deadline = Instant::now() + Duration::from_secs(2);
    while !joined() {
        assert!(
            Instant::now() < deadline,
            "retired owner did not actually join"
        );
        std::thread::yield_now();
    }
    assert!(
        !completion.finished(),
        "the external source still owns the payload"
    );
    assert!(pipeline.payload_gate.try_acquire().is_none());
    drop(ingress);
    assert!(
        !released.is_released(),
        "the old reference target must still retain ingress after refusal"
    );
    assert!(!completion.finished());
    while !completion.finished() {
        // Match the existing production turn with the SAME complete latest Arc.
        let _ = pipeline.install_settings(disabled.clone());
        assert!(
            Instant::now() < deadline,
            "retained target did not release payload without maintenance"
        );
        std::thread::yield_now();
    }
    assert!(
        released.is_released(),
        "accepted publication is not actual payload destruction"
    );
    let current = pipeline.active.read().unwrap();
    let plan = current.as_ref().unwrap();
    assert!(Arc::ptr_eq(&plan.settings, &disabled));
    assert!(plan.active.is_none());
    assert_ne!(plan.acknowledgements & REFERENCE_ACK, 0);
}
