use super::*;
use crate::evidence_pipeline_worker::capture_fixture::CaptureFixture;
use crate::observation_pipeline::{
    ingress::{ObservationIngress, ObservationIngressLoss, liquidation_item_for_test as item},
    open_interest_audit::{CaptureBindingAuthority, OpenInterestAuditIngress},
    open_interest_source::supervisor::OpenInterestHistorySupervisor,
    owner_context::ObservationOwnerContext,
    status::ObservationCache,
};
use std::{
    path::PathBuf,
    sync::{RwLock, atomic::AtomicBool},
};
use v2_market_dataset::{
    BaseCaptureRunId, ObservationFamilyCapture, read_observation_family, replay_liquidation_records,
};
use v2_market_observation::{DataClass, ObservationFamily, ObservationPayload};
use v2_runtime_core::{SettingsCandidate, SettingsPort};
const FAMILY: ObservationFamily = ObservationFamily::ForcedLiquidation;
static NEXT_ROOT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
#[path = "publication_spec.rs"]
mod publication;
fn fixture_root(time_us: u64) -> PathBuf {
    std::env::temp_dir().join(format!(
        "v2-liquidation-owner-record-{}-{time_us}-{}",
        std::process::id(),
        NEXT_ROOT.fetch_add(1, Ordering::Relaxed)
    ))
}
#[test]
fn native_fixture_roots_are_distinct_even_when_the_clock_is_equal() {
    assert_ne!(fixture_root(1234), fixture_root(1234));
}
struct Fixture {
    state: OwnerState,
    root: PathBuf,
    id: BaseCaptureRunId,
    base: CaptureFixture,
}
impl Fixture {
    fn new() -> Self {
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        c.observation_policy.forced_liquidation_bridge = true;
        c.observation_policy.companion_recording_enabled = true;
        c.dataset_policy.segment_rows = 64;
        c.dataset_policy.retention_segments = 8;
        let s = SettingsPort::new().apply(c).unwrap();
        let root = fixture_root(crate::now_us());
        std::fs::create_dir(&root).unwrap_or_else(|error| {
            panic!("fixture root claim failed at {}: {error}", root.display())
        });
        let id = BaseCaptureRunId::new("liquidation-owner-record").unwrap();
        let mut base = crate::evidence_recorder::empty_recorder_status();
        base.source_revision = s.revision();
        base.source_fingerprint = s.fingerprint();
        base.capture_run_id = id.as_str().into();
        let base = CaptureFixture::new(&s, Arc::new(RwLock::new(base)));
        let authority = CaptureBindingAuthority::default();
        let (ingress, receiver) =
            ObservationIngress::bounded_linked(s.clone(), Some(base.link()), authority.clone());
        let (audit, audit_receiver) = OpenInterestAuditIngress::bounded_with_gate(
            4,
            authority.clone(),
            ingress.publication_gate(),
        );
        let context = ObservationOwnerContext {
            recording_root: Some(root.clone()),
            base_recorder_status: Some(base.metadata()),
            current_open_interest_status: Arc::new(RwLock::new(None)),
            history_supervisor: Arc::new(OpenInterestHistorySupervisor::start().unwrap()),
            audit_ingress: audit,
            audit_receiver,
            capture_authority: authority,
        };
        let state = OwnerState::new(
            receiver,
            ingress,
            s,
            ObservationCache::new(),
            Arc::new(AtomicBool::new(true)),
            context,
        );
        let mut f = Self {
            state,
            root,
            id,
            base,
        };
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            f.state.supervisor.refresh_snapshot(&mut f.state.recorder);
            let binding = f.state.authority.bind_exact(f.id.as_str());
            let ready = f.state.recorder.recorder.is_some() && binding.recorder().is_some();
            drop(binding);
            if ready {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "actual recorder and binding did not become ready"
            );
            thread::sleep(Duration::from_millis(1));
        }
        f
    }
    fn publish(&mut self, generation: u64, received: u64) {
        assert_eq!(
            self.state
                .ingress
                .try_publish(item(&self.state.settings, generation, received)),
            crate::observation_pipeline::ingress::IngressOutcome::Accepted
        );
    }
    fn consume(&mut self) {
        self.state.current = self.state.receiver.try_next();
        assert!(self.state.current.is_some());
        self.state.process_current_unit(&mut |_| {});
    }
    fn capture(&mut self) -> ObservationFamilyCapture {
        super::super::shutdown_spec::shutdown(&mut self.state);
        let capture = read_observation_family(
            &self.root,
            &self.id,
            self.state.settings.revision(),
            self.state.settings.fingerprint(),
            FAMILY,
        )
        .unwrap();
        eprintln!(
            "liquidation fixture root={} records={} losses={} incomplete={}",
            self.root.display(),
            capture.records.len(),
            capture.losses.len(),
            capture.incomplete.is_some()
        );
        capture
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        super::super::shutdown_spec::shutdown(&mut self.state);
        std::fs::remove_dir_all(&self.root).unwrap_or_else(|error| {
            panic!("fixture cleanup failed at {}: {error}", self.root.display())
        });
    }
}
#[test]
fn actual_owner_raw_and_stale_timer_replay_from_the_real_companion_file() {
    let mut f = Fixture::new();
    let now = crate::now_us() - 1000;
    f.publish(1, now);
    f.consume();
    let later = f.state.liquidation.view().unwrap().assessed_at_us
        + f.state.settings.candidate().liquidation_freshness_us
        + 1;
    f.state.refresh_unit(later, &mut |_| {});
    let expected = f.state.liquidation.view().unwrap();
    assert_eq!(f.state.families[3].observed, 1);
    let capture = f.capture();
    assert!(capture.incomplete.is_none());
    assert_eq!(capture.records.len(), 2);
    assert!(capture.records.iter().all(|r| r.liquidation.is_some()));
    assert_eq!(
        capture
            .records
            .iter()
            .filter(|r| r.observation.header.data_class != DataClass::QualityMetadata)
            .count(),
        1
    );
    assert_eq!(
        replay_liquidation_records(&capture.records, &f.state.settings).unwrap(),
        Some(expected)
    );
}
#[test]
fn retired_queued_raw_flushes_cached_timer_and_survives_generic_family_rejection() {
    let mut f = Fixture::new();
    let now = crate::now_us() - 10_000;
    f.publish(1, now);
    f.consume();
    f.publish(1, now + 400);
    let s = f.state.settings.clone();
    let source = item(&s, 2, now + 200).observation.header.sample.source;
    assert!(f.state.ingress.record_scoped_liquidation_loss(
        ObservationIngressLoss {
            family: FAMILY,
            source_generation: 2,
            provider_sequence: 0,
            event_time_us: now + 200,
            receive_time_us: now + 200
        },
        source,
        &s
    ));
    f.state.refresh_unit(now + 200, &mut |_| {});
    f.state.refresh_unit(now + 300, &mut |_| {});
    // Retain the accepted older item while the independent generic cursor is ahead.
    f.state.families[3].generation = 2;
    let before = f.state.families[3].observed;
    let expected = f.state.liquidation.view().unwrap();
    f.consume();
    assert_eq!(f.state.families[3].observed, before);
    assert_eq!(f.state.liquidation.view(), Some(expected));
    let capture = f.capture();
    assert_eq!(capture.records.len(), 4);
    assert_eq!(
        capture
            .records
            .iter()
            .filter(|r| matches!(
                r.observation.payload,
                ObservationPayload::ForcedLiquidationDetails(_)
            ))
            .count(),
        2
    );
    assert_eq!(
        replay_liquidation_records(&capture.records, &s).unwrap(),
        Some(expected)
    );
}
#[test]
fn absent_derived_view_keeps_one_raw_write_and_the_original_family_count() {
    let mut f = Fixture::new();
    f.state.liquidation.without_derived_for_test();
    f.publish(1, crate::now_us() - 1000);
    f.consume();
    assert_eq!(f.state.families[3].observed, 1);
    assert!(f.state.liquidation.view().is_none());
    let capture = f.capture();
    assert_eq!(capture.records.len(), 1);
    assert!(capture.records[0].liquidation.is_none());
}
#[test]
fn cold_quality_marker_has_no_provider_activity_and_replays_with_generation_zero() {
    let mut f = Fixture::new();
    f.state.refresh_unit(crate::now_us(), &mut |_| {});
    let expected = f.state.liquidation.view().unwrap();
    assert_eq!(f.state.families[3].observed, 0);
    let capture = f.capture();
    assert_eq!(capture.records.len(), 1);
    let row = &capture.records[0];
    assert_eq!(
        row.observation.header.data_class,
        DataClass::QualityMetadata
    );
    assert_eq!(row.observation.header.sample.source.source_generation, 0);
    assert_eq!(row.observation.header.sample.event_time_us, 0);
    assert_eq!(
        replay_liquidation_records(&capture.records, &f.state.settings).unwrap(),
        Some(expected)
    );
}

#[test]
fn exhaustion_without_a_recorder_remains_fatal_for_later_capture_attachment() {
    let mut f = Fixture::new();
    f.state.liquidation.exhaust_ordinal_for_test();
    let work = item(&f.state.settings, 1, crate::now_us() - 1000);
    f.state
        .liquidation
        .apply_and_record(&work, crate::now_us(), None);
    f.state.refresh_unit(crate::now_us(), &mut |_| {});
    let capture = f.capture();
    assert!(capture.incomplete.is_some());
    assert!(capture.records.is_empty());
}

#[path = "record_control_spec.rs"]
mod control;
