use super::{super::open_interest_audit::CaptureBinding as Binding, *};
use crate::evidence_pipeline_worker::capture_fixture::CaptureFixture;
use crate::observation_pipeline::status::persist_ingress_losses;
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};
use v2_market_dataset::{BaseCaptureRunId, ObservationRecorderSet, read_observation_family};
use v2_runtime_core::{SettingsCandidate, SettingsPort};
#[path = "poison_spec.rs"]
mod poison_spec;

static NEXT_ROOT: AtomicU64 = AtomicU64::new(1);

fn fixture() -> (PathBuf, SharedSettingsSnapshot, CaptureFixture) {
    fixture_with_capacity(1)
}

fn fixture_with_capacity(
    loss_capacity: usize,
) -> (PathBuf, SharedSettingsSnapshot, CaptureFixture) {
    let root = std::env::temp_dir().join(format!(
        "v2-bound-loss-{}-{}",
        std::process::id(),
        NEXT_ROOT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.reference_price_bridge = true;
    candidate.observation_policy.companion_recording_enabled = true;
    candidate.observation_policy.loss_lineage_capacity = loss_capacity;
    candidate.observation_policy.high_rate_queue_capacity = 1;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    let mut status = crate::evidence_recorder::empty_recorder_status();
    status.source_revision = settings.revision();
    status.source_fingerprint = settings.fingerprint();
    status.capture_run_id = "loss-a".to_owned();
    (
        root,
        settings.clone(),
        CaptureFixture::new(&settings, Arc::new(RwLock::new(status))),
    )
}

fn loss(family: ObservationFamily, sequence: u64) -> ObservationIngressLoss {
    ObservationIngressLoss {
        family,
        source_generation: 1,
        provider_sequence: sequence,
        event_time_us: sequence,
        receive_time_us: sequence + 1,
    }
}

struct RetireOnDrop {
    ingress: ObservationIngress,
    worker: Option<std::thread::JoinHandle<()>>,
}
impl RetireOnDrop {
    fn join(mut self) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while !self.worker.as_ref().unwrap().is_finished() {
            assert!(
                Instant::now() < deadline,
                "capture retirement did not finish after loss drain"
            );
            std::thread::yield_now();
        }
        self.worker.take().unwrap().join().unwrap();
    }
}
impl Drop for RetireOnDrop {
    fn drop(&mut self) {
        drop(self.ingress.take_losses());
        if let Some(worker) = self.worker.take() {
            let deadline = Instant::now() + Duration::from_secs(2);
            while !worker.is_finished() && Instant::now() < deadline {
                std::thread::yield_now();
            }
            // A broken retirement must fail the test, not pin panic cleanup.
            if worker.is_finished() {
                let _ = worker.join();
            }
        }
    }
}

#[test]
fn loss_and_family_overflow_remain_in_a_when_the_current_recorder_is_b() {
    let (root, settings, base) = fixture();
    let a = BaseCaptureRunId::new("loss-a").unwrap();
    let b = BaseCaptureRunId::new("loss-b").unwrap();
    let recorder_a = Arc::new(
        ObservationRecorderSet::start(root.clone(), settings.clone(), a.clone(), 4, 4).unwrap(),
    );
    let recorder_b = Arc::new(
        ObservationRecorderSet::start(root.clone(), settings.clone(), b.clone(), 4, 4).unwrap(),
    );
    let authority = CaptureBindingAuthority::default();
    authority.publish(Some(recorder_a.clone()));
    let (ingress, _receiver) =
        ObservationIngress::bounded_linked(settings.clone(), Some(base.link()), authority.clone());
    for family in [
        ObservationFamily::ExecutedTrade,
        ObservationFamily::ReferencePrice,
    ] {
        ingress.record_loss(loss(family, 7));
        ingress.record_loss(loss(family, 8));
    }
    base.set_capture(&settings, b.as_str());
    let rotate_authority = authority.clone();
    let next = recorder_b.clone();
    let worker = std::thread::spawn(move || {
        assert!(rotate_authority.publish(Some(next)));
    });
    let retire = RetireOnDrop {
        ingress: ingress.clone(),
        worker: Some(worker),
    };
    let deadline = Instant::now() + Duration::from_secs(2);
    while authority.has_active_epoch() && !retire.worker.as_ref().unwrap().is_finished() {
        assert!(
            Instant::now() < deadline,
            "capture retirement did not start"
        );
        std::thread::yield_now();
    }
    assert!(
        !retire.worker.as_ref().unwrap().is_finished(),
        "retirement must not pass pending loss bindings"
    );
    assert!(persist_ingress_losses(&ingress, None));
    retire.join();
    authority.publish(None);
    Arc::try_unwrap(recorder_a).ok().unwrap().close().unwrap();
    Arc::try_unwrap(recorder_b).ok().unwrap().close().unwrap();
    for family in [
        ObservationFamily::ExecutedTrade,
        ObservationFamily::ReferencePrice,
    ] {
        let stored_a = read_observation_family(
            &root,
            &a,
            settings.revision(),
            settings.fingerprint(),
            family,
        )
        .unwrap();
        let stored_b = read_observation_family(
            &root,
            &b,
            settings.revision(),
            settings.fingerprint(),
            family,
        )
        .unwrap();
        assert_eq!(
            stored_a.losses.len(),
            1,
            "pending loss must stay with original A"
        );
        assert_eq!(stored_a.losses[0].provider_sequence, 7);
        assert_eq!(
            stored_a.lineage_overflow, 1,
            "overflow belongs to original family and capture"
        );
        assert!(stored_b.losses.is_empty());
        assert_eq!(stored_b.lineage_overflow, 0);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn previously_unbound_loss_never_upgrades_into_the_next_capture() {
    let (root, settings, base) = fixture();
    let b = BaseCaptureRunId::new("loss-b").unwrap();
    let recorder = Arc::new(
        ObservationRecorderSet::start(root.clone(), settings.clone(), b.clone(), 4, 4).unwrap(),
    );
    let authority = CaptureBindingAuthority::default();
    let (ingress, _receiver) =
        ObservationIngress::bounded_linked(settings.clone(), Some(base.link()), authority.clone());
    ingress.record_loss(loss(ObservationFamily::ExecutedTrade, 7));
    base.set_capture(&settings, b.as_str());
    authority.publish(Some(recorder.clone()));
    assert!(persist_ingress_losses(&ingress, None));
    authority.publish(None);
    Arc::try_unwrap(recorder).ok().unwrap().close().unwrap();
    let stored = read_observation_family(
        &root,
        &b,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::ExecutedTrade,
    )
    .unwrap();
    assert!(
        stored.losses.is_empty(),
        "B cannot inherit a loss that was admitted unbound"
    );
    assert_eq!(
        ingress.take_losses().len(),
        1,
        "unbound pending evidence must not be silently discarded"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn unbound_overflow_survives_generation_presentation_resets() {
    let (root, settings, base) = fixture();
    let (ingress, _receiver) = ObservationIngress::bounded_linked(
        settings,
        Some(base.link()),
        CaptureBindingAuthority::default(),
    );
    let family = ObservationFamily::ExecutedTrade;
    ingress.record_loss(loss(family, 7));
    ingress.record_loss(loss(family, 8));
    let mut next = loss(family, 9);
    next.source_generation = 2;
    ingress.record_loss(next);
    let telemetry = &ingress.partitions[0].telemetry;
    assert_eq!(
        telemetry.drops.load(Ordering::Acquire),
        3,
        "trade presentation counter retains lifetime losses"
    );
    assert_eq!(
        telemetry.unbound_lineage_overflow.load(Ordering::Acquire),
        2,
        "unbound audit overflow is not generation-local"
    );
    assert!(persist_ingress_losses(&ingress, None));
    let pending = ingress.take_losses();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].provider_sequence, 7);
    assert!(!root.exists());
}

#[test]
fn bound_drain_inspects_entries_behind_unbound_prefix_and_releases_the_epoch() {
    let (root, settings, base) = fixture_with_capacity(2);
    let a = BaseCaptureRunId::new("loss-a").unwrap();
    let recorder = Arc::new(
        ObservationRecorderSet::start(root.clone(), settings.clone(), a.clone(), 4, 4).unwrap(),
    );
    let authority = CaptureBindingAuthority::default();
    let (ingress, _receiver) =
        ObservationIngress::bounded_linked(settings.clone(), Some(base.link()), authority.clone());
    let family = ObservationFamily::ExecutedTrade;
    ingress.record_loss(loss(family, 7));
    authority.publish(Some(recorder.clone()));
    ingress.record_loss(loss(family, 8));
    assert!(persist_ingress_losses(&ingress, None));
    let pending = ingress.take_losses();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].provider_sequence, 7);
    authority.publish(None);
    Arc::try_unwrap(recorder).ok().unwrap().close().unwrap();
    let stored = read_observation_family(
        &root,
        &a,
        settings.revision(),
        settings.fingerprint(),
        family,
    )
    .unwrap();
    assert_eq!(stored.losses.len(), 1);
    assert_eq!(stored.losses[0].provider_sequence, 8);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn contended_loss_lane_is_not_quiescent_and_overflow_stays_in_its_epoch() {
    let (root, settings, base) = fixture();
    let a = BaseCaptureRunId::new("loss-a").unwrap();
    let recorder = Arc::new(
        ObservationRecorderSet::start(root.clone(), settings.clone(), a.clone(), 4, 4).unwrap(),
    );
    let authority = CaptureBindingAuthority::default();
    authority.publish(Some(recorder.clone()));
    let (ingress, _receiver) =
        ObservationIngress::bounded_linked(settings.clone(), Some(base.link()), authority.clone());
    let family = ObservationFamily::ExecutedTrade;
    ingress.record_loss(loss(family, 7));
    let locked = ingress.partitions[0].telemetry.losses.lock().unwrap();
    ingress.record_loss(loss(family, 8));
    ingress.close();
    assert!(ingress.publishers_finished());
    assert!(
        !persist_ingress_losses(&ingress, None),
        "failed lock cannot establish empty bound lanes"
    );
    drop(locked);
    assert!(persist_ingress_losses(&ingress, None));
    authority.publish(None);
    Arc::try_unwrap(recorder).ok().unwrap().close().unwrap();
    let stored = read_observation_family(
        &root,
        &a,
        settings.revision(),
        settings.fingerprint(),
        family,
    )
    .unwrap();
    assert_eq!(stored.losses.len(), 1);
    assert_eq!(stored.lineage_overflow, 1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn bound_loss_storage_charges_the_actual_binding_and_fixed_unbound_counters() {
    let plain = std::mem::size_of::<ObservationIngressLoss>();
    let bound = std::mem::size_of::<super::losses::BoundIngressLoss>();
    let source_bytes = std::mem::size_of::<Option<v2_market_dataset::ObservationLossSource>>();
    assert_eq!(bound, plain + std::mem::size_of::<Binding>() + source_bytes);
    assert_eq!(
        ObservationFamily::ALL.len() * std::mem::size_of::<AtomicU64>(),
        96
    );
    eprintln!(
        "BOUND_LOSS_BYTES={bound};PLAIN_LOSS_BYTES={plain};SOURCE_BYTES={source_bytes};UNBOUND_COUNTER_BYTES=96"
    );
}

#[test]
fn full_channel_loss_keeps_the_item_binding_if_base_status_changes_before_send() {
    use v2_runtime_core::{
        AggressorSide, AggressorTradeEvent, MarketEvent, SourceIdentity, SourceVenue,
    };
    let (root, settings, base) = fixture();
    let a = BaseCaptureRunId::new("loss-a").unwrap();
    let recorder = Arc::new(
        ObservationRecorderSet::start(root.clone(), settings.clone(), a.clone(), 4, 4).unwrap(),
    );
    let authority = CaptureBindingAuthority::default();
    authority.publish(Some(recorder.clone()));
    let (ingress, mut receiver) =
        ObservationIngress::bounded_linked(settings.clone(), Some(base.link()), authority.clone());
    let item = |sequence| {
        crate::observation_pipeline::mapper::map_accepted_event(
            &MarketEvent::AggressorTrade(AggressorTradeEvent {
                source: SourceIdentity {
                    venue: SourceVenue::FuturesPerpetual,
                    instrument: "BTCUSDT".to_owned(),
                    sequence,
                    event_time_us: sequence,
                    receive_time_us: sequence + 1,
                    source_revision: settings.revision(),
                    source_fingerprint: settings.fingerprint(),
                },
                side: AggressorSide::Buy,
                price: 100.0,
                quantity: 1.0,
            }),
            &settings,
        )
        .unwrap()
    };
    assert_eq!(ingress.try_publish(item(7)), IngressOutcome::Accepted);
    assert_eq!(
        ingress.try_publish_observed(item(8), |phase| {
            if phase == AdmissionPhase::BeforeSend {
                base.set_capture(&settings, "loss-b");
            }
        }),
        IngressOutcome::Full
    );
    assert!(persist_ingress_losses(&ingress, None));
    drop(receiver.try_next().unwrap());
    authority.publish(None);
    Arc::try_unwrap(recorder).ok().unwrap().close().unwrap();
    let stored = read_observation_family(
        &root,
        &a,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::ExecutedTrade,
    )
    .unwrap();
    assert_eq!(stored.losses.len(), 1);
    assert_eq!(stored.losses[0].provider_sequence, 8);
    assert_eq!(stored.lineage_overflow, 0);
    fs::remove_dir_all(root).unwrap();
}
