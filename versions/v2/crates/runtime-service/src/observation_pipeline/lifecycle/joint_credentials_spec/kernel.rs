//! Actual canonical, post-accept, evidence and composite operator entry points.
use super::{
    Case,
    ownership::{self, until},
};
use crate::{
    RuntimeState, evidence_pipeline::EvidencePipeline, observation_pipeline::ObservationPipeline,
    operator_projection::OperatorProjection,
};
use serde_json::{Value, json};
use std::fs;
use std::{
    path::Path,
    sync::{Arc, Mutex, RwLock},
};
use v2_market_data_binance::ParsedFuturesEvent;
use v2_market_dataset::{
    BaseCaptureRunId, CompatibleDatasetSegment, DatasetRecord, SegmentManifest,
    read_compatible_segment, verify_capture_run,
};
use v2_market_observation::{ObservationFamily as F, ObservationSnapshot};
use v2_runtime_core::{
    FileSettingsRepository, MarketEvent, OperatorSnapshot, SessionRuntime, SettingsPort,
    SharedSettingsSnapshot, decode_operator_snapshot, encode_operator_snapshot,
};

pub(super) struct Kernel {
    pub state: Arc<Mutex<RuntimeState>>,
    pub evidence: EvidencePipeline,
    pub projection: OperatorProjection,
    pub settings: SharedSettingsSnapshot,
    pub expected: Vec<DatasetRecord>,
    accepted: u64,
}
impl Kernel {
    pub(super) fn new(port: SettingsPort, settings: SharedSettingsSnapshot, root: &Path) -> Self {
        let runtime = SessionRuntime::new(port.clone(), 32);
        assert!(Arc::ptr_eq(
            runtime.applied_settings_snapshot().unwrap(),
            &settings
        ));
        Self {
            state: Arc::new(Mutex::new(RuntimeState {
                runtime,
                settings: port,
                staged: settings.candidate().clone(),
                repository: FileSettingsRepository::new(root.join("settings.snapshot")),
                status: "joint-source fixture".into(),
                market_status: None,
                futures_market_status: None,
                spot_status: None,
                open_interest_status: None,
                market_enabled: false,
            })),
            evidence: EvidencePipeline::start(32),
            projection: OperatorProjection::start(),
            settings,
            expected: Vec::with_capacity(16),
            accepted: 0,
        }
    }
    pub(super) fn plan(&self, pipeline: &ObservationPipeline) -> bool {
        crate::market_worker_observation::apply_observation_plan_if_current(
            &self.state,
            pipeline,
            &self.settings,
        )
    }
    pub(super) fn accept(&mut self, pipeline: &ObservationPipeline, event: MarketEvent) {
        let expected = DatasetRecord::from_attributed_market_event(&event, &self.settings);
        let rejection = crate::workers_market::accept_polled_event(
            &self.state,
            &self.projection,
            &self.evidence,
            Some(event),
            None,
            pipeline,
        );
        assert!(
            rejection.is_none(),
            "canonical depth rejection: {rejection:?}"
        );
        self.accepted(expected);
    }
    pub(super) fn accept_futures(
        &mut self,
        pipeline: &ObservationPipeline,
        event: ParsedFuturesEvent,
    ) {
        let expected = DatasetRecord::from_attributed_market_event(&event.event, &self.settings);
        assert!(
            crate::workers_market::accept_polled_futures_event(
                &self.state,
                &self.projection,
                &self.evidence,
                Some(event),
                pipeline
            )
            .is_none()
        );
        self.accepted(expected);
    }
    fn accepted(&mut self, expected: DatasetRecord) {
        self.accepted += 1;
        let now = expected.receive_time_us;
        let mut state = self.state.lock().unwrap();
        assert_eq!(
            state.runtime.canonical_revision(),
            self.accepted,
            "canonical input was refused"
        );
        state.runtime.supervise_open_positions_at(now);
        assert_eq!(state.runtime.supervision().ticks, self.accepted);
        assert!(Arc::ptr_eq(
            state.runtime.applied_settings_snapshot().unwrap(),
            &self.settings
        ));
        let observation = state.runtime.market_observation().unwrap();
        drop(state);
        self.expected.push(expected);
        until("evidence accepted the new canonical input", || {
            let s = self.evidence.status();
            s.snapshot.generated_at_us >= now && s.queue.depth == 0
        });
        // Keep the capacity-one presentation bypass secondary, but wait between
        // fixture phases so unrelated drops cannot hide a publication failure.
        until("projection consumed the accepted input", || {
            let v = self.projection.snapshot();
            v.revision == self.accepted
                && v.source_timestamp_us == observation.source_timestamp_us
                && v.last_sequence == observation.market.last_update_id
        });
    }
    pub(super) fn publish(&self, pipeline: &ObservationPipeline) -> OperatorSnapshot {
        let initial = crate::operator_snapshot::snapshot_with_evidence(
            &self.state.lock().unwrap(),
            self.projection.snapshot(),
            self.projection.drops(),
            self.evidence.status(),
        );
        let published = RwLock::new(initial);
        until("complete composite operator refresh", || {
            crate::workers_observer::try_refresh_operator_snapshot(
                &self.state,
                &self.projection,
                &self.evidence,
                &published,
                pipeline,
            )
        });
        let snapshot = published.into_inner().unwrap();
        let wire = encode_operator_snapshot(&snapshot);
        let decoded = decode_operator_snapshot(&wire).unwrap();
        assert_eq!(encode_operator_snapshot(&decoded), wire);
        assert_eq!(
            [
                snapshot.ingress_latency.count,
                snapshot.canonical_latency.count,
                snapshot.evidence_processing.count
            ],
            [13; 3]
        );
        assert_eq!(
            [
                decoded.ingress_latency.count,
                decoded.canonical_latency.count,
                decoded.evidence_processing.count
            ],
            [0; 3]
        );
        // Exact legacy wire omissions/escaping; no market value, clock, identity,
        // distribution, appendix or other native field may be normalized away.
        let mut expected = snapshot.clone();
        expected.ingress_latency.count = 0;
        expected.canonical_latency.count = 0;
        expected.evidence_processing.count = 0;
        for value in [
            &mut expected.evidence.executed_flow.limitation,
            &mut expected.evidence.liquidity.limitation,
            &mut expected.evidence.derivatives.limitation,
            &mut expected.evidence.forced_flow.limitation,
            &mut expected.evidence.liquidity.source,
        ] {
            *value = value.replace(['^', '#', '~', ',', ':', '|'], "/");
        }
        assert_eq!(
            decoded, expected,
            "operator wire contract changed public state"
        );
        assert_eq!(snapshot.canonical_revision, self.accepted);
        assert_eq!(snapshot.ticks, self.accepted);
        assert_eq!(
            (snapshot.applied_revision, snapshot.applied_fingerprint),
            (
                Some(self.settings.revision()),
                Some(self.settings.fingerprint())
            )
        );
        snapshot
    }
}

pub(super) fn record_value(r: &DatasetRecord) -> Value {
    json!({"sequence_first":r.sequence_first,"sequence":r.sequence,"previous_sequence":r.previous_sequence,"source_generation":r.source_generation,"record_type":r.record_type,"event_family":r.event_family,"instrument":r.instrument,"source":r.source,"event_time_us":r.event_time_us,"receive_time_us":r.receive_time_us,"schema_version":r.schema_version,"measurement_schema_version":r.measurement_schema_version,"feature_version":r.feature_version,"source_revision":r.source_revision,"source_fingerprint":r.source_fingerprint,"payload_schema":r.payload_schema,"payload_json":r.payload_json,"loss_stage":r.loss_stage,"loss_count":r.loss_count})
}
#[allow(
    clippy::too_many_arguments,
    reason = "Test proof freezes the exact input protocol, not a production API."
)]
pub(super) fn proof(
    case: Case,
    settings: &SharedSettingsSnapshot,
    capture: &str,
    expected: &[DatasetRecord],
    s: &ObservationSnapshot,
    o: &OperatorSnapshot,
    phases: [[u64; 6]; 2],
    sampled: &[u64],
    end: u64,
    fault: u64,
) -> Value {
    assert!(
        o.observation_appendix.is_some(),
        "composite publication omitted observations"
    );
    let stable = json!({
        "canonical_revision":o.canonical_revision,"ticks":o.ticks,"checksum":o.market_checksum,"retained_bids":o.retained_bid_levels,"retained_asks":o.retained_ask_levels,"last_sequence":o.market_last_sequence,"global_ratio":s.global_account.unwrap().latest.unwrap().details.long_short_ratio,"global_change":s.global_account_change.unwrap().series.value,"mark":s.reference.unwrap().mark.unwrap().fact.price,"index":s.reference.unwrap().index.unwrap().fact.price,"oi":s.open_interest.unwrap().current.unwrap().open_interest_base,"liquidation_samples":s.liquidation.unwrap().window.retained_samples,"public_counts":s.families.iter().filter(|v|[F::ExecutedTrade,F::ReferencePrice,F::CurrentOpenInterest,F::ForcedLiquidation,F::FundingPolicy,F::ProviderBasis,F::GlobalAccountRatio].contains(&v.family)).map(|v|json!([v.family.code(),v.observed,v.lost,v.availability.code()])).collect::<Vec<_>>()});
    json!({
        "schema":1,"case":case.name(),"scenario_pid":std::process::id(),"revision":settings.revision(),"fingerprint":settings.fingerprint(),"capture":capture,"expected_base":expected.iter().map(record_value).collect::<Vec<_>>(),"phases":phases,"sampled_times":sampled,"period_end":end,"fault_observed_us":fault,"stable":stable})
}

pub(super) fn verify_base(
    p: &Value,
    root: &Path,
    id: &BaseCaptureRunId,
    revision: u64,
    fingerprint: u64,
) {
    let base = root.join("base").join(id.as_str());
    let integrity = verify_capture_run(&base);
    assert!(integrity.complete, "base replay: {integrity:?}");
    let mut actual = Vec::new();
    let mut evidence_rows = 0;
    for path in ownership::files(&base)
        .iter()
        .filter(|path| path.to_string_lossy().ends_with(".manifest.json"))
    {
        let m: SegmentManifest = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert!(m.complete && m.incomplete_reason.is_none() && m.loss_ranges.is_empty());
        let CompatibleDatasetSegment::Current(rows) = read_compatible_segment(
            &base.join(m.parquet_file),
            m.schema_version,
            &m.feature_versions,
        )
        .unwrap() else {
            panic!("new fixture wrote legacy rows")
        };
        for row in rows {
            assert!(row.loss_stage.is_none() && row.loss_count == 0);
            assert_eq!(
                (row.source_revision, row.source_fingerprint),
                (revision, fingerprint)
            );
            if row.record_type == "normalized_market_event" {
                actual.push(record_value(&row));
            } else {
                assert_eq!(row.record_type, "evidence_snapshot");
                evidence_rows += 1;
            }
        }
    }
    assert_eq!(
        actual,
        p["expected_base"].as_array().unwrap().clone(),
        "recorded canonical inputs changed"
    );
    assert_eq!(actual.len(), 13);
    assert_eq!(evidence_rows, 13);
}
