use super::spec::{point_context, point_row};
use crate::observation::{
    BaseCaptureRunId, ObservationAdmission, ObservationRecord, ObservationRecorderSet,
    RecorderTestGate, read_observation_family,
};
use std::{
    cell::Cell,
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
use v2_market_observation::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort, SharedSettingsSnapshot};
static NEXT: AtomicU64 = AtomicU64::new(1);

struct Capture {
    root: PathBuf,
    settings: SharedSettingsSnapshot,
    id: BaseCaptureRunId,
    recorder: Option<ObservationRecorderSet>,
    gate: RecorderTestGate,
}
impl Capture {
    fn new(enabled: bool, family: ObservationFamily) -> Self {
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        c.observation_policy.reference_price_bridge = enabled;
        c.observation_policy.current_open_interest_bridge = enabled;
        c.observation_policy.companion_recording_enabled = true;
        c.observation_policy.reference_queue_capacity = 1;
        let settings = SettingsPort::new().apply(c).unwrap();
        let root = std::env::temp_dir().join(format!(
            "v2-input-admission-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let id = BaseCaptureRunId::new("recorded-input-admission").unwrap();
        let (recorder, gate) = ObservationRecorderSet::start_with_blocked_family(
            root.clone(),
            settings.clone(),
            id.clone(),
            1,
            8,
            family,
        )
        .unwrap();
        Self {
            root,
            settings,
            id,
            recorder: Some(recorder),
            gate,
        }
    }
    fn row(&self) -> ObservationRecord {
        let mut row = point_row();
        row.observation.header.sample.source.settings_revision = self.settings.revision();
        row.observation.header.sample.source.settings_fingerprint = self.settings.fingerprint();
        row
    }
    fn close(&mut self) {
        self.gate.release();
        self.recorder.take().unwrap().close().unwrap();
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        self.gate.release();
        if let Some(r) = self.recorder.take() {
            let _ = r.close();
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn accepted_context_is_byte_charged_once_and_full_never_materializes_observer_data() {
    let family = ObservationFamily::ReferencePrice;
    let mut c = Capture::new(true, family);
    let row = c.row();
    let context = point_context();
    let expected =
        crate::observation::record::encoded_record_len(&row.clone().with_input_context(context))
            .unwrap();
    let materialized = Cell::new(0);
    for (index, expected_outcome) in [ObservationAdmission::Accepted, ObservationAdmission::Full]
        .into_iter()
        .enumerate()
    {
        let outcome = c
            .recorder
            .as_ref()
            .unwrap()
            .try_record_with_input_context_lazy(
                row.observation,
                c.settings.clone(),
                None,
                || {
                    materialized.set(materialized.get() + 1);
                    Some(context)
                },
                || Box::new([]),
            );
        assert_eq!(outcome, expected_outcome, "attempt={index}");
    }
    assert_eq!(
        materialized.get(),
        1,
        "only the reserved item materializes observer context"
    );
    let status = c.recorder.as_ref().unwrap().status(family);
    assert_eq!(status.byte_high_water, expected);
    c.close();
    let capture = read_observation_family(
        &c.root,
        &c.id,
        c.settings.revision(),
        c.settings.fingerprint(),
        family,
    )
    .unwrap();
    assert_eq!(capture.records.len(), 1);
    assert_eq!(capture.records[0].input_context.as_deref(), Some(&context));
}

#[test]
fn disabled_family_does_not_call_context_or_metric_factories() {
    let mut c = Capture::new(false, ObservationFamily::ReferencePrice);
    let calls = Cell::new(0);
    let outcome = c
        .recorder
        .as_ref()
        .unwrap()
        .try_record_with_input_context_lazy(
            c.row().observation,
            c.settings.clone(),
            None,
            || {
                calls.set(calls.get() + 1);
                Some(point_context())
            },
            || {
                calls.set(calls.get() + 1);
                Box::new([])
            },
        );
    assert_eq!(outcome, ObservationAdmission::Unavailable);
    assert_eq!(calls.get(), 0);
    c.close();
}

#[test]
fn current_oi_admission_preserves_original_point_provenance() {
    let family = ObservationFamily::CurrentOpenInterest;
    let mut c = Capture::new(true, family);
    let mut observation = c.row().observation;
    observation.header.family = family;
    observation.header.sample.source.route = SourceRoute::CurrentOpenInterest;
    observation.header.limitations =
        LimitationSet::from_codes([LimitationCode::ProviderUnitNotExplicit]);
    observation.payload = ObservationPayload::CurrentOpenInterest {
        open_interest_base: 10.0,
        requested_cadence_us: 1_000_000,
        observed_cadence_us: None,
        rate_limited: false,
    };
    let policy = OpenInterestPolicy {
        freshness_us: 5_000_000,
        max_join_skew_us: 100,
        metric_window_us: 1_000_000,
    };
    let mut owner = OpenInterestReducer::new(policy).unwrap();
    let outcome = owner.apply(observation, observation.header.sample.receive_time_us);
    let view = owner.snapshot();
    let state = crate::OpenInterestRecordContext {
        outcome,
        freshness_us: policy.freshness_us,
        max_join_skew_us: policy.max_join_skew_us,
        metric_window_us: policy.metric_window_us,
        relative_inputs: view.relative_inputs,
        marked_inputs: view.marked_inputs,
    };
    let mut context = point_context();
    context.point.as_mut().unwrap().producer = PointProducerKind::CurrentOpenInterest;
    assert_eq!(
        c.recorder
            .as_ref()
            .unwrap()
            .try_record_open_interest_with_input_context(
                observation,
                vec![view.relative_change, view.marked_quote_amount].into_boxed_slice(),
                state,
                c.settings.clone(),
                Some(context)
            ),
        ObservationAdmission::Accepted
    );
    c.close();
    let capture = read_observation_family(
        &c.root,
        &c.id,
        c.settings.revision(),
        c.settings.fingerprint(),
        family,
    )
    .unwrap();
    assert_eq!(capture.records[0].input_context.as_deref(), Some(&context));
}
