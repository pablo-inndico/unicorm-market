use super::*;
use crate::observation::{
    BaseCaptureRunId, ObservationRecord, RecorderTestGate, read_observation_family,
};
use std::{
    cell::Cell,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
use v2_market_observation::{liquidation::*, *};
use v2_runtime_core::{SettingsCandidate, SettingsPort};
const FAMILY: ObservationFamily = ObservationFamily::ForcedLiquidation;
static NEXT: AtomicU64 = AtomicU64::new(1);
struct Fixture {
    recorder: Option<ObservationRecorderSet>,
    gate: RecorderTestGate,
    root: PathBuf,
    id: BaseCaptureRunId,
}
impl Fixture {
    fn new() -> Self {
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        c.observation_policy.forced_liquidation_bridge = true;
        c.observation_policy.companion_recording_enabled = true;
        c.observation_policy.liquidation_queue_capacity = 1;
        let s = SettingsPort::new().apply(c).unwrap();
        let root = std::env::temp_dir().join(format!(
            "v2-liquidation-admission-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let id = BaseCaptureRunId::new("liquidation-admission").unwrap();
        let (recorder, gate) = ObservationRecorderSet::start_with_blocked_family(
            root.clone(),
            s,
            id.clone(),
            1,
            4,
            FAMILY,
        )
        .unwrap();
        Self {
            recorder: Some(recorder),
            gate,
            root,
            id,
        }
    }
    fn recorder(&self) -> &ObservationRecorderSet {
        self.recorder.as_ref().unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.gate.release();
        if let Some(r) = self.recorder.take() {
            let _ = r.close();
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
fn row(s: &SharedSettingsSnapshot) -> ObservationRecord {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::ForcedLiquidation,
        IdentityProvenance::PayloadVerified,
        1,
        s.revision(),
        s.fingerprint(),
    );
    let h = ObservationHeader::new(
        DataClass::DirectMarketEvent,
        FAMILY,
        ProviderSampleIdentity::new(source, 0, 999, 1000).unwrap(),
        [LimitationCode::PartialProviderCoverage],
    );
    let d = LiquidationDetails {
        instrument: LiquidationInstrument::new("BTCUSDT").unwrap(),
        side: LiquidationOrderSide::Sell,
        status: LiquidationOrderStatus::Filled,
        quantity_unit: LiquidationQuantityUnit::BaseAsset,
        order_price: 100.0,
        average_price: 100.0,
        original_quantity: 1.0,
        last_filled_quantity: 1.0,
        filled_quantity: 1.0,
        trade_time_us: 998,
    };
    let mut r = LiquidationReducer::new(s.operation_profile().policy.fast_window_us, 4).unwrap();
    r.apply(d, h);
    ObservationRecord::with_liquidation(
        Observation::new(h, ObservationPayload::ForcedLiquidationDetails(d)),
        LiquidationRecordContext {
            ordinal: 1,
            pre_input_assessed_at_us: 0,
            refresh_at_us: 1000,
            owner_generation: 1,
            quality: crate::LiquidationQualityInputs {
                read: crate::LiquidationQualityRead::Healthy,
                loss_generation: 0,
                loss_receive_time_us: 0,
                opaque_generation: 0,
                missing_input_at_us: 0,
                invalid_input_at_us: 0,
            },
            result: r.view(),
        },
    )
}
#[test]
fn full_refusal_is_lazy_and_retains_one_exact_loss() {
    let f = Fixture::new();
    let recorder = f.recorder();
    let s = recorder.settings_snapshot().clone();
    let row = row(&s);
    let ctx = **row.liquidation.as_ref().unwrap();
    assert_eq!(
        recorder.try_record_liquidation_lazy(row.observation, s.clone(), || ctx),
        ObservationAdmission::Accepted
    );
    let calls = Cell::new(0);
    assert_eq!(
        recorder.try_record_liquidation_lazy(row.observation, s, || {
            calls.set(calls.get() + 1);
            ctx
        }),
        ObservationAdmission::Full
    );
    assert_eq!(calls.get(), 0);
    assert_eq!(recorder.status(FAMILY).drops, 1);
    assert_eq!(recorder.status(FAMILY).depth, 1);
}
#[test]
fn equal_value_foreign_settings_are_mutation_free_before_materialization() {
    let f = Fixture::new();
    let recorder = f.recorder();
    let s = recorder.settings_snapshot();
    let row = row(s);
    let ctx = **row.liquidation.as_ref().unwrap();
    let foreign = SettingsPort::new().apply(s.candidate().clone()).unwrap();
    assert_eq!(foreign.fingerprint(), s.fingerprint());
    let before = recorder.status(FAMILY);
    assert_eq!(
        recorder.try_record_liquidation_lazy(row.observation, foreign, || panic!(
            "foreign settings must not materialize context"
        )),
        ObservationAdmission::StaleSettings
    );
    assert_eq!(recorder.status(FAMILY), before);
    assert!(ctx.ordinal > 0);
}
#[test]
fn final_unavailable_attempt_marks_same_capture_incomplete_without_a_later_frame() {
    let mut f = Fixture::new();
    let recorder = f.recorder();
    let s = recorder.settings_snapshot().clone();
    let mut row = row(&s);
    row.observation.header.data_class = DataClass::QualityMetadata;
    row.observation.header.sample.source.provenance = IdentityProvenance::RouteConfigured;
    row.observation.header.sample.event_time_us = 0;
    row.observation.header.limitations = LimitationSet::from_codes([
        LimitationCode::PartialProviderCoverage,
        LimitationCode::ProviderNotReported,
    ]);
    row.observation.payload = ObservationPayload::LiquidationAssessment { ordinal: 1 };
    let held = recorder.families[usize::from(FAMILY.code() - 1)]
        .lifecycle
        .write()
        .unwrap();
    assert_eq!(
        recorder.try_record_liquidation_lazy(row.observation, s.clone(), || panic!(
            "unreadable lifecycle must not materialize"
        )),
        ObservationAdmission::Unavailable
    );
    drop(held);
    f.gate.release();
    assert!(
        f.recorder.take().unwrap().close().is_err(),
        "refused final attempt must prohibit COMPLETE"
    );
    let capture =
        read_observation_family(&f.root, &f.id, s.revision(), s.fingerprint(), FAMILY).unwrap();
    assert!(capture.incomplete.is_some());
    assert!(capture.records.is_empty());
}

#[test]
fn actual_marker_is_persisted_once_without_incrementing_market_records() {
    let mut f = Fixture::new();
    f.gate.release();
    let recorder = f.recorder();
    let s = recorder.settings_snapshot().clone();
    let mut row = row(&s);
    let mut ctx = **row.liquidation.as_ref().unwrap();
    assert_eq!(
        recorder.try_record_liquidation_lazy(row.observation, s.clone(), || ctx),
        ObservationAdmission::Accepted
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while recorder.status(FAMILY).records < 1 {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    ctx.ordinal = 2;
    ctx.pre_input_assessed_at_us = ctx.result.assessed_at_us;
    ctx.refresh_at_us += 1;
    ctx.result.assessed_at_us += 1;
    let h = &mut row.observation.header;
    h.data_class = DataClass::QualityMetadata;
    h.sample.source.provenance = IdentityProvenance::RouteConfigured;
    h.sample.event_time_us = 0;
    h.sample.receive_time_us = ctx.result.assessed_at_us;
    h.limitations = LimitationSet::from_codes([
        LimitationCode::PartialProviderCoverage,
        LimitationCode::ProviderNotReported,
    ]);
    row.observation.payload = ObservationPayload::LiquidationAssessment { ordinal: 2 };
    assert_eq!(
        recorder.try_record_liquidation_lazy(row.observation, s.clone(), || ctx),
        ObservationAdmission::Accepted
    );
    while recorder.status(FAMILY).records < 2 {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(recorder.status(FAMILY).market_records, 1);
    f.recorder.take().unwrap().close().unwrap();
    let capture =
        read_observation_family(&f.root, &f.id, s.revision(), s.fingerprint(), FAMILY).unwrap();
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
}
#[test]
fn callback_unwind_releases_item_and_prevents_false_complete() {
    let mut f = Fixture::new();
    let recorder = f.recorder();
    let s = recorder.settings_snapshot().clone();
    let row = row(&s);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        recorder.try_record_liquidation_lazy(row.observation, s, || {
            panic!("controlled liquidation materialization unwind")
        })
    }));
    assert!(result.is_err());
    assert_eq!(recorder.status(FAMILY).depth, 0);
    assert_eq!(recorder.status(FAMILY).bytes, 0);
    f.gate.release();
    assert!(f.recorder.take().unwrap().close().is_err());
}
