use super::*;
use crate::{
    RpiDepthGenerationMetadata, RpiDepthGenerationReason, RpiDepthGenerationRecord, RpiDepthRecord,
    RpiDepthRecorder, RpiDepthRecorderAdmission, RpiDepthRecorderConfig,
};
use v2_market_observation::{
    RpiDepthDelta, RpiDepthGridEndpoint, RpiDepthGridFilter, RpiDepthGridProvenance,
    RpiDepthObservation, RpiDepthSnapshot,
};
use v2_runtime_core::{ExactBookLevel, InstrumentGrid, PriceTicks, QuantityLots};

#[test]
fn explicit_assessment_rejects_untimed_historical_overflow_before_any_reconstruction() {
    let mut c = Capture::new();
    assert_eq!(
        c.recorder
            .as_ref()
            .unwrap()
            .try_record_lineage_overflow(ObservationFamily::HistoricalOpenInterest, 1),
        ObservationAdmission::Accepted
    );
    c.close();
    let error = c
        .replay(Request {
            assessed_at_us: Some(u64::MAX),
            ..Request::default()
        })
        .expect_err("untimed history makes the whole explicit request unprovable");
    assert_eq!(
        error.first_divergent_input,
        "open-interest/history-audit-overflow"
    );
}

fn records(c: &Capture) -> Vec<RpiDepthRecord> {
    let grid = InstrumentGrid::from_increments("0.10", "0.001").unwrap();
    let identity = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::RpiDepth,
        IdentityProvenance::PayloadVerified,
        1,
        c.settings.revision(),
        c.settings.fingerprint(),
    );
    let provenance = RpiDepthGridProvenance {
        endpoint: RpiDepthGridEndpoint::BinanceUsdMExchangeInfo,
        market_family: MarketFamily::UsdM,
        symbol: identity.pair,
        price_filter: RpiDepthGridFilter::PriceFilterTickSize,
        quantity_filter: RpiDepthGridFilter::LotSizeStepSize,
        metadata_fetch_time_us: 80,
        source_generation: 1,
    };
    let level = |price, quantity| ExactBookLevel {
        price: PriceTicks(price),
        quantity: QuantityLots(quantity),
    };
    vec![
        RpiDepthRecord::Generation(RpiDepthGenerationRecord {
            identity,
            previous_generation: None,
            transition_time_us: 90,
            reason: RpiDepthGenerationReason::Started,
            metadata: RpiDepthGenerationMetadata::Exact { grid, provenance },
        }),
        RpiDepthRecord::Observation(RpiDepthObservation::Snapshot(RpiDepthSnapshot {
            identity,
            last_update_id: 100,
            event_time_us: 100,
            transaction_time_us: 99,
            transport_receive_time_us: 200,
            admission_time_us: 300,
            apply_ordinal: 0,
            grid,
            grid_provenance: Some(provenance),
            bids: vec![level(1_000, 10)],
            asks: vec![level(1_001, 10)],
            provider_hides_crossed_levels: true,
        })),
        RpiDepthRecord::Observation(RpiDepthObservation::Delta(RpiDepthDelta {
            identity,
            event_time_us: 120,
            transaction_time_us: 119,
            first_update_id: 100,
            final_update_id: 101,
            previous_final_update_id: 100,
            transport_receive_time_us: 150,
            admission_time_us: 310,
            apply_ordinal: 1,
            grid,
            grid_provenance: Some(provenance),
            bids: vec![level(1_000, 12)],
            asks: vec![],
        })),
    ]
}

fn config(capacity: usize) -> RpiDepthRecorderConfig {
    RpiDepthRecorderConfig {
        item_capacity: capacity,
        byte_capacity: 32_768,
        segment_max_bytes: 8_192,
        retention_segments: 4,
        loss_lineage_capacity: 4,
    }
}

fn record(c: &Capture) -> Vec<RpiDepthRecord> {
    let rows = records(c);
    let recorder =
        RpiDepthRecorder::start(c.root.clone(), c.settings.clone(), c.id.clone(), config(8))
            .unwrap();
    for row in &rows {
        assert_eq!(
            recorder.try_record(row.clone(), c.settings.clone()),
            RpiDepthRecorderAdmission::Accepted
        );
    }
    recorder.close().unwrap();
    rows
}

#[test]
fn buffered_transport_inversion_preserves_source_apply_order_and_original_clocks() {
    let mut c = Capture::new();
    let rows = record(&c);
    c.close();
    let expected = crate::replay_rpi_depth_records(&rows, 1_000).unwrap();
    let result = c.replay(Request::default()).unwrap();
    assert_eq!(result.rpi_depth, O::Reconstructed(expected));
    assert_eq!(result.rpi_capture.records, rows);
    let native = result
        .timeline
        .iter()
        .filter(|v| {
            matches!(
                v.origin,
                crate::combined::ReplayTimelineOrigin::RpiRecord(_)
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        native.iter().map(|v| v.causal_key.0).collect::<Vec<_>>(),
        [90, 300, 310]
    );
    assert_eq!(
        native
            .iter()
            .map(|v| v.transport_receive_time_us)
            .collect::<Vec<_>>(),
        [90, 200, 150]
    );
    assert_eq!(result.assessed_at_us, 310);
    assert!(crate::verify_capture_run(&c.base).complete);
}

#[test]
fn first_future_origin_is_selected_across_ordinary_and_native_rpi_evidence() {
    let mut c = Capture::new();
    record(&c);
    for (sequence, at) in [(1, 200), (2, 350)] {
        c.record(ObservationRecord::from(observation(
            &c.settings,
            ObservationFamily::ExecutedTrade,
            sequence,
            at,
        )));
    }
    c.close();
    for (cut, path) in [
        (250, "rpi-depth/record-1"),
        (150, "observation/family-01/generation-1/sequence-1"),
        (50, "rpi-depth/record-0"),
    ] {
        let error = c
            .replay(Request {
                assessed_at_us: Some(cut),
                ..Request::default()
            })
            .unwrap_err();
        assert_eq!(error.first_divergent_input, path, "cut={cut}");
    }
}

#[test]
fn rpi_recorder_loss_remains_attributed_without_revoking_the_normal_base() {
    let mut c = Capture::new();
    let rows = records(&c);
    let (recorder, gate) = RpiDepthRecorder::start_with_blocked_worker(
        c.root.clone(),
        c.settings.clone(),
        c.id.clone(),
        config(2),
    )
    .unwrap();
    for row in &rows[..2] {
        assert_eq!(
            recorder.try_record(row.clone(), c.settings.clone()),
            RpiDepthRecorderAdmission::Accepted
        );
    }
    assert_eq!(
        recorder.try_record(rows[2].clone(), c.settings.clone()),
        RpiDepthRecorderAdmission::Full
    );
    gate.release();
    recorder.close().unwrap();
    c.record(liquidation(&c));
    c.close();
    let result = c.replay(Request::default()).unwrap();
    assert_eq!(result.rpi_depth, O::RecordedOnly(L::UnresolvedLossScope));
    assert_eq!(result.rpi_capture.losses.len(), 1);
    assert_eq!(result.rpi_capture.losses[0].admission_time_us, 310);
    assert!(matches!(result.liquidation, O::Reconstructed(_)));
    assert!(crate::verify_capture_run(&c.base).complete);
}
