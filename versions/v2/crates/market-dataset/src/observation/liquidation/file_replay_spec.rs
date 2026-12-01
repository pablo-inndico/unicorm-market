use super::*;
use crate::observation::{
    LiquidationQualityInputs, LiquidationQualityRead, LiquidationRecordContext,
    ObservationAdmission, ObservationLossCause, ObservationLossLineage, ObservationRecord,
    ObservationRecorderSet, read_observation_family,
};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
use v2_market_observation::{liquidation::*, *};
use v2_runtime_core::{SettingsCandidate, SettingsPort};
const FAMILY: ObservationFamily = ObservationFamily::ForcedLiquidation;
static NEXT: AtomicU64 = AtomicU64::new(1);
struct Fixture {
    recorder: Option<ObservationRecorderSet>,
    root: PathBuf,
    id: BaseCaptureRunId,
    s: SharedSettingsSnapshot,
}
impl Fixture {
    fn new() -> Self {
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        c.observation_policy.forced_liquidation_bridge = true;
        c.observation_policy.companion_recording_enabled = true;
        let s = SettingsPort::new().apply(c).unwrap();
        let id = BaseCaptureRunId::new("liquidation-file-proof").unwrap();
        let root = std::env::temp_dir().join(format!(
            "v2-liquidation-file-proof-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let recorder =
            ObservationRecorderSet::start(root.clone(), s.clone(), id.clone(), 1, 4).unwrap();
        Self {
            recorder: Some(recorder),
            root,
            id,
            s,
        }
    }
    fn row(&self, known: u64, opaque: u64) -> ObservationRecord {
        let source = SourceIdentity::new(
            VenueId::Binance,
            MarketFamily::UsdM,
            PairIdentity::new("BTCUSDT").unwrap(),
            SourceRoute::ForcedLiquidation,
            IdentityProvenance::PayloadVerified,
            1,
            self.s.revision(),
            self.s.fingerprint(),
        );
        let h = ObservationHeader::new(
            DataClass::DirectMarketEvent,
            FAMILY,
            ProviderSampleIdentity::new(source, 0, 1000, 1000).unwrap(),
            [LimitationCode::PartialProviderCoverage],
        );
        let d = LiquidationDetails {
            instrument: LiquidationInstrument::new("BTCUSDT").unwrap(),
            side: LiquidationOrderSide::Sell,
            status: LiquidationOrderStatus::Filled,
            quantity_unit: LiquidationQuantityUnit::BaseAsset,
            order_price: 999.0,
            average_price: 100.0,
            original_quantity: 7.0,
            last_filled_quantity: 1.0,
            filled_quantity: 2.0,
            trade_time_us: 999,
        };
        let mut r =
            LiquidationReducer::new(self.s.operation_profile().policy.fast_window_us, 256).unwrap();
        r.apply(d, h);
        r.advance(1000);
        let mut flags = LimitationSet::default();
        if known > 1000 {
            flags.insert(LimitationCode::InvalidProviderValue);
        } else if known > 0 {
            r.record_loss(source, known);
        }
        if opaque > 0 {
            flags.insert(LimitationCode::AdmissionLoss);
            flags.insert(LimitationCode::SourceSaturated);
        }
        let quality = LiquidationQualityInputs {
            read: LiquidationQualityRead::Healthy,
            loss_generation: u64::from(known > 0),
            loss_receive_time_us: known,
            opaque_generation: opaque,
            missing_input_at_us: 0,
            invalid_input_at_us: 0,
        };
        ObservationRecord::with_liquidation(
            Observation::new(h, ObservationPayload::ForcedLiquidationDetails(d)),
            LiquidationRecordContext {
                ordinal: 1,
                pre_input_assessed_at_us: 0,
                refresh_at_us: 1000,
                owner_generation: 1,
                quality,
                result: qualify_liquidation_view(r.view(), &self.s, flags),
            },
        )
    }
    fn write(&self, row: &ObservationRecord) {
        let ctx = **row.liquidation.as_ref().unwrap();
        assert_eq!(
            self.recorder.as_ref().unwrap().try_record_liquidation_lazy(
                row.observation,
                self.s.clone(),
                || ctx
            ),
            ObservationAdmission::Accepted
        );
    }
    fn loss(&self, generation: u64, received: u64) {
        assert_eq!(
            self.recorder.as_ref().unwrap().try_record_loss(
                FAMILY,
                ObservationLossLineage {
                    source_scope: None,
                    lineage_schema_version: 2,
                    cause_code: ObservationLossCause::IngressFull as u16,
                    source_generation: generation,
                    provider_sequence: 0,
                    event_time_us: received,
                    receive_time_us: received,
                    historical_tuple: None
                }
            ),
            ObservationAdmission::Accepted
        );
    }
    fn close(&mut self) -> Result<(), String> {
        self.recorder.take().unwrap().close()
    }
    fn replay(&self) -> Result<Option<LiquidationWindowView>, LiquidationReplayError> {
        replay_liquidation_family(&self.root, &self.id, &self.s)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(r) = self.recorder.take() {
            let _ = r.close();
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
#[test]
fn actual_complete_file_reconstructs_the_exact_recorded_assessment() {
    for contextual in [false, true] {
        let mut f = Fixture::new();
        let row = f.row(0, 0);
        let expected = contextual.then_some(row.liquidation.as_ref().unwrap().result);
        if contextual {
            f.write(&row);
        } else {
            assert_eq!(
                f.recorder
                    .as_ref()
                    .unwrap()
                    .try_record(row.observation, f.s.clone()),
                ObservationAdmission::Accepted
            );
        }
        f.close().unwrap();
        assert_eq!(f.replay().unwrap(), expected);
    }
}
#[test]
fn failed_final_attempt_cannot_present_a_valid_prefix_as_a_complete_family() {
    let mut f = Fixture::new();
    let row = f.row(0, 0);
    f.write(&row);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while f.recorder.as_ref().unwrap().status(FAMILY).records < 1 {
        assert!(
            std::time::Instant::now() < deadline,
            "prefix was not persisted before failure"
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    f.recorder.as_ref().unwrap().mark_accounting_failed(FAMILY);
    assert!(f.close().is_err());
    let capture =
        read_observation_family(&f.root, &f.id, f.s.revision(), f.s.fingerprint(), FAMILY).unwrap();
    assert!(capture.incomplete.is_some());
    assert!(
        crate::replay_liquidation_records(std::slice::from_ref(&row), &f.s)
            .unwrap()
            .is_some()
    );
    assert!(f.replay().is_err());
}
#[test]
fn unassessed_positive_loss_tail_refuses_whole_family_semantics() {
    let mut f = Fixture::new();
    f.write(&f.row(0, 0));
    f.loss(1, 1100);
    f.close().unwrap();
    assert!(f.replay().is_err());
}
#[test]
fn generation_zero_is_unknown_and_cannot_be_claimed_as_retired() {
    let mut f = Fixture::new();
    f.write(&f.row(0, 0));
    f.loss(0, 900);
    f.close().unwrap();
    assert!(f.replay().is_err());
}
#[test]
fn unknown_time_loss_requires_opaque_coverage_not_positive_known_time() {
    let mut f = Fixture::new();
    f.write(&f.row(900, 0));
    f.loss(1, 0);
    f.close().unwrap();
    assert!(f.replay().is_err());
}
#[test]
fn covered_opaque_loss_remains_unavailable_without_fabricated_zero() {
    for time in [0, 900, 1100] {
        let mut f = Fixture::new();
        let row = f.row(0, 1);
        let expected = row.liquidation.as_ref().unwrap().result;
        f.write(&row);
        f.loss(1, time);
        f.close().unwrap();
        assert_eq!(f.replay().unwrap(), Some(expected));
        assert_eq!(expected.sides[1].notional, None);
    }
}
#[test]
fn covered_future_loss_is_invalid_quality_and_never_advances_assessment() {
    for time in [900, 1100] {
        let mut f = Fixture::new();
        let row = f.row(time, 0);
        let expected = row.liquidation.as_ref().unwrap().result;
        f.write(&row);
        f.loss(1, time);
        f.close().unwrap();
        assert_eq!(f.replay().unwrap(), Some(expected));
        assert_eq!(expected.assessed_at_us, 1000);
    }
}
#[test]
fn unrecorded_loss_scope_overflow_cannot_certify_a_complete_family() {
    let mut f = Fixture::new();
    f.write(&f.row(0, 0));
    f.recorder
        .as_ref()
        .unwrap()
        .try_record_lineage_overflow(FAMILY, 1);
    let _ = f.close();
    assert!(f.replay().is_err());
}
#[test]
fn later_capture_without_the_cold_prefix_does_not_seed_saved_totals() {
    let mut f = Fixture::new();
    let mut row = f.row(0, 0);
    row.liquidation.as_mut().unwrap().ordinal = 2;
    f.write(&row);
    f.close().unwrap();
    assert!(f.replay().is_err());
}

#[test]
fn independently_proven_retirement_covers_an_older_unknown_time_loss() {
    let mut f = Fixture::new();
    let mut row = f.row(0, 0);
    let ctx = row.liquidation.as_mut().unwrap();
    ctx.owner_generation = 2;
    ctx.quality.loss_generation = 2;
    ctx.quality.loss_receive_time_us = 900;
    let mut r = LiquidationReducer::new(ctx.result.window_us, 256).unwrap();
    r.advance(1000);
    ctx.result = qualify_liquidation_view(
        r.view(),
        &f.s,
        LimitationSet::from_codes([LimitationCode::AdmissionLoss]),
    );
    let expected = ctx.result;
    f.write(&row);
    f.loss(1, 0);
    f.close().unwrap();
    assert_eq!(f.replay().unwrap(), Some(expected));
}
