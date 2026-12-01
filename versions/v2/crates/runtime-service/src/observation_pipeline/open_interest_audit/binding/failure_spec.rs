//! Reason provenance must not acquire, retry or change a capture lease.
use super::*;
use CaptureBindingFailureReason as Reason;
use std::{
    fs,
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
};
use v2_runtime_core::{SettingsCandidate, SettingsPort};

fn rejected(binding: CaptureBinding, reason: Reason) {
    assert!(binding.id().is_none());
    assert!(binding.recorder().is_none());
    assert_eq!(binding.failure_reason(), Some(reason));
    assert_eq!(binding.clone().failure_reason(), Some(reason));
}
#[test]
fn legacy_unbound_is_explicitly_unobserved() {
    rejected(CaptureBinding::unbound(), Reason::Unobserved);
    assert_eq!(Reason::Unobserved.label(), "UNOBSERVED");
}
#[test]
fn missing_epoch_is_preserved_through_exact_binding() {
    let authority = CaptureBindingAuthority::default();
    rejected(authority.bind(), Reason::AuthorityNoEpoch);
    rejected(authority.bind_exact("expected"), Reason::AuthorityNoEpoch);
}
#[test]
fn busy_authority_is_preserved_after_the_lock_is_released() {
    let authority = CaptureBindingAuthority::default();
    let held = authority.current.write().unwrap();
    let binding = authority.bind_exact("expected");
    drop(held);
    rejected(binding, Reason::AuthorityContended);
}
#[test]
fn poisoned_authority_is_distinct_from_contention() {
    let authority = CaptureBindingAuthority::default();
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let _held = authority.current.write().unwrap();
            panic!("controlled authority poison");
        }))
        .is_err()
    );
    rejected(authority.bind_exact("expected"), Reason::AuthorityPoisoned);
}

struct Fixture {
    authority: CaptureBindingAuthority,
    recorder: Option<Arc<ObservationRecorderSet>>,
    root: PathBuf,
}
impl Fixture {
    fn new(label: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("v2-binding-reason-{label}-{}", std::process::id()));
        let mut candidate = SettingsCandidate::minimal("BTCUSDT");
        candidate.observation_policy.companion_recording_enabled = true;
        candidate.observation_policy.executed_trade_bridge = true;
        let settings = SettingsPort::new().apply(candidate).unwrap();
        let recorder = Arc::new(
            ObservationRecorderSet::start(
                root.clone(),
                settings,
                BaseCaptureRunId::new(label).unwrap(),
                2,
                2,
            )
            .unwrap(),
        );
        let authority = CaptureBindingAuthority::default();
        assert!(authority.publish(Some(recorder.clone())));
        Self {
            authority,
            recorder: Some(recorder),
            root,
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        assert!(self.authority.publish(None));
        Arc::try_unwrap(self.recorder.take().unwrap())
            .ok()
            .unwrap()
            .close()
            .unwrap();
        fs::remove_dir_all(&self.root).unwrap();
    }
}
#[test]
fn bound_reason_and_clone_drop_accounting_remain_exact() {
    let fixture = Fixture::new("reason-bound");
    let recorder = fixture.recorder.as_ref().unwrap();
    let binding = fixture
        .authority
        .bind_exact(recorder.base_capture_run_id().as_str());
    assert_eq!(binding.failure_reason(), None);
    assert_eq!(binding.id(), Some(recorder.base_capture_run_id()));
    let clone = binding.clone();
    let current = fixture.authority.current.read().unwrap();
    let epoch = current.as_ref().unwrap();
    assert_eq!(epoch.consumers.load(Ordering::Acquire), 2);
    assert_eq!(epoch.producers.load(Ordering::Acquire), 0);
    drop(clone);
    assert_eq!(epoch.consumers.load(Ordering::Acquire), 1);
    drop(binding);
    assert_eq!(epoch.consumers.load(Ordering::Acquire), 0);
}
#[test]
fn mismatch_and_revocation_never_gain_a_recorder_or_leak_a_consumer() {
    let fixture = Fixture::new("reason-revoked");
    rejected(
        fixture.authority.bind_exact("other-capture"),
        Reason::AuthorityIdMismatch,
    );
    let current = fixture.authority.current.read().unwrap();
    let epoch = current.as_ref().unwrap();
    assert_eq!(epoch.consumers.load(Ordering::Acquire), 0);
    epoch.accepting.store(false, Ordering::Release);
    rejected(
        fixture.authority.bind_exact("reason-revoked"),
        Reason::AuthorityRevoked,
    );
    assert_eq!(epoch.consumers.load(Ordering::Acquire), 0);
    assert_eq!(epoch.producers.load(Ordering::Acquire), 0);
}

#[test]
fn enclosing_layout_growth_is_explicit_and_fixed() {
    use crate::observation_pipeline::{
        ingress::{BoundIngressLoss, ObservationIngressLoss},
        mapper::{ObservationWorkItem, PointContext},
        open_interest_audit::HistoricalAuditItem,
    };
    use std::mem::size_of;
    use v2_market_observation::{ObservationHeader, TypedObservation};
    #[allow(dead_code)]
    struct OldLoss {
        loss: ObservationIngressLoss,
        binding: Option<Arc<()>>,
        source_scope: Option<v2_market_dataset::ObservationLossSource>,
    }
    #[allow(dead_code)]
    struct OldWork {
        point: PointContext,
        observation: TypedObservation,
        settings: v2_runtime_core::SharedSettingsSnapshot,
        admitted_at_us: u64,
        binding: Option<Arc<()>>,
    }
    #[allow(dead_code)]
    struct OldAudit {
        disposition: Option<v2_market_dataset::HistoricalOpenInterestDisposition>,
        lineage: Option<v2_market_dataset::ObservationLossLineage>,
        binding: Option<Arc<()>>,
    }
    let binding = size_of::<CaptureBinding>();
    assert!(binding <= 2 * size_of::<usize>());
    assert_eq!(size_of::<Option<Reason>>(), 1);
    let old = [
        size_of::<OldWork>(),
        size_of::<OldLoss>(),
        size_of::<OldAudit>(),
        size_of::<(ObservationHeader, u64)>(),
    ];
    let new = [
        size_of::<ObservationWorkItem>(),
        size_of::<BoundIngressLoss>(),
        size_of::<HistoricalAuditItem>(),
        size_of::<(ObservationHeader, u64, Option<Reason>)>(),
    ];
    let delta: [usize; 4] = std::array::from_fn(|i| new[i].checked_sub(old[i]).unwrap());
    assert!(delta.iter().all(|d| *d <= 8));
    println!(
        "BINDING_LAYOUT old={old:?} new={new:?} deltas={delta:?} binding={binding} witness_capacity=8192 witness_extra_bytes={}",
        delta[3] * 8192
    );
}
