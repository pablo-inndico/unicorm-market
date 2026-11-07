//! Pre-binding contention must defer without consuming authority or an ordinal.
use super::super::fixture::{request, settings};
use super::*;
use v2_market_data_binance::positioning::GlobalAccountRequestAdmission as A;
#[test]
fn healthy_held_mutex_defers_then_binds_the_same_ordinal_without_a_slot_or_loss() {
    let (_, settings) = settings();
    let custody = PositioningCustody::new(settings.clone(), 3).unwrap();
    let guard = custody.state.lock().unwrap();
    let deferred = custody.try_bind(request(1));
    let legacy = custody.bind(request(1));
    drop(guard);
    assert_eq!(
        deferred,
        Ok(A::Deferred),
        "ordinary contention is not terminal"
    );
    assert_eq!(
        legacy,
        Err(Error::Unavailable),
        "legacy API must stay compatible"
    );
    let health = custody.health().unwrap();
    assert_eq!(
        (
            health.bindings,
            health.notices,
            health.unknown_lineage_overflows
        ),
        (0, 0, 0)
    );
    assert!(!health.fail_closed && !health.retired);
    assert_eq!(
        custody.try_bind(request(1)),
        Ok(A::Bound(SourceProvenance::new(
            settings.revision(),
            settings.fingerprint()
        )))
    );
    assert_eq!(custody.health().unwrap().bindings, 1);
    assert_eq!(custody.try_bind(request(1)), Err(Error::InvalidSequence));
}
#[test]
fn retired_authority_is_an_error_even_when_its_mutex_is_held() {
    let (_, settings) = settings();
    let custody = PositioningCustody::new(settings, 3).unwrap();
    custody.retire();
    let guard = custody.state.lock().unwrap();
    assert_eq!(custody.try_bind(request(1)), Err(Error::Retired));
    drop(guard);
}
#[test]
fn poisoned_custody_is_fatal_instead_of_deferred() {
    let (_, settings) = settings();
    let custody = PositioningCustody::new(settings, 3).unwrap();
    let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = custody.state.lock().unwrap();
        panic!("controlled custody poison");
    }));
    assert_eq!(
        failure.unwrap_err().downcast_ref::<&str>(),
        Some(&"controlled custody poison")
    );
    assert_eq!(custody.try_bind(request(1)), Err(Error::Unavailable));
}
#[test]
fn sticky_failed_custody_remains_fatal_while_held() {
    let (_, settings) = settings();
    let custody = PositioningCustody::new(settings, 3).unwrap();
    custody.unknown();
    let guard = custody.state.lock().unwrap();
    assert_eq!(custody.try_bind(request(1)), Err(Error::Unavailable));
    drop(guard);
}
#[test]
fn closed_gate_or_stale_capture_epoch_never_defers_or_binds_while_custody_is_held() {
    use super::super::{control::CaptureAuthority, factory::CaptureCustody};
    use crate::observation_pipeline::ingress::gate::PublicationGate;
    for stale in [false, true] {
        let (_, settings) = settings();
        let inner = Arc::new(PositioningCustody::new(settings, 3).unwrap());
        let authority = Arc::new(CaptureAuthority::default());
        let epoch = authority.observe(true);
        let gate = PublicationGate::default();
        let outer = CaptureCustody {
            inner: inner.clone(),
            authority: authority.clone(),
            epoch,
            gate: gate.clone(),
        };
        if stale {
            authority.observe(false);
        } else {
            gate.close();
        }
        let guard = inner.state.lock().unwrap();
        assert_eq!(outer.try_bind(request(1)), Err(Error::Unavailable));
        drop(guard);
        assert_eq!(inner.health().unwrap().bindings, 0);
    }
}
