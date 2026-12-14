use super::*;
use v2_market_observation::RpiDepthObservation;
use v2_runtime_core::{
    BookApplyOutcome, BookDepth, ContextAggregator, DepthDelta, DepthSnapshot, LocalOrderBook,
    MarketEvent, MarketEvidenceStage, MarketObservationKind, MarketObservationSnapshot,
};

pub(super) fn write(
    root: &Path,
    settings: &v2_runtime_core::SharedSettingsSnapshot,
) -> (BaseCaptureRunId, PathBuf) {
    let inputs = rpi_fixture::Inputs::new(settings);
    let [
        crate::RpiDepthRecord::Observation(RpiDepthObservation::Snapshot(seed)),
        _,
    ] = inputs.pair(0, 0)
    else {
        panic!("fixture snapshot")
    };
    let recorder = AsyncDatasetRecorder::start(settings.clone(), root.to_path_buf()).unwrap();
    let id = BaseCaptureRunId::new(recorder.status().capture_run_id).unwrap();
    let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L1000);
    let snapshot = DepthSnapshot {
        symbol: "BTCUSDT".to_owned(),
        last_update_id: 1000,
        source_generation: 1,
        grid: seed.grid,
        bids: seed.bids,
        asks: seed.asks,
        exchange_time_us: 1_000_000,
        received_time_us: 1_000_000,
    };
    assert_eq!(
        book.apply_snapshot_event(&snapshot),
        BookApplyOutcome::Applied
    );
    let mut context = ContextAggregator::from_settings(Some(settings.clone()));
    let cold = context.snapshot();
    let mut evidence = MarketEvidenceStage::from_settings(Some(settings.clone()));
    let event = MarketEvent::DepthSnapshot(snapshot);
    evidence.apply(&event, &book.snapshot(), &cold);
    recorder.try_record(DatasetRecord::from_attributed_market_event(
        &event, settings,
    ));
    recorder.try_record(DatasetRecord::from_replayable_evidence(
        evidence.snapshot(),
        evidence.replay_policy(),
        &cold,
    ));
    let delta = DepthDelta {
        symbol: "BTCUSDT".to_owned(),
        first_update_id: 999,
        final_update_id: 1001,
        previous_final_update_id: Some(997),
        source_generation: 1,
        grid: seed.grid,
        bids: vec![v2_runtime_core::ExactBookLevel {
            price: v2_runtime_core::PriceTicks(200_010),
            quantity: v2_runtime_core::QuantityLots(1001),
        }],
        asks: vec![],
        exchange_time_us: 2_000_000,
        received_time_us: 2_000_000,
    };
    assert_eq!(book.apply_delta(&delta), BookApplyOutcome::Applied);
    let state = book.snapshot();
    assert_eq!(
        (state.retained_bid_levels, state.retained_ask_levels),
        (1000, 1000)
    );
    for (side, start, direction) in [
        (&state.exact_bids, 200_010_i64, -1),
        (&state.exact_asks, 200_011, 1),
    ] {
        for (n, level) in side.iter().enumerate() {
            assert_eq!(level.price.0, start + direction * n as i64);
            assert_eq!(
                level.quantity.0,
                if direction == -1 && n == 0 {
                    1001
                } else {
                    1000
                }
            );
        }
    }
    let event = MarketEvent::Depth(delta);
    evidence.apply(&event, &state, &cold);
    recorder.try_record(DatasetRecord::from_attributed_market_event(
        &event, settings,
    ));
    recorder.try_record(DatasetRecord::from_replayable_evidence(
        evidence.snapshot(),
        evidence.replay_policy(),
        &cold,
    ));
    let observation = MarketObservationSnapshot {
        kind: MarketObservationKind::Cadence,
        observed_at_us: 5_000_000,
        source_timestamp_us: state.last_exchange_time_us,
        market: state.clone(),
        context: context.sample_at(5_000_000, &state, None),
        last_trade_price: None,
        mark_price: None,
        reference_window_us: settings.operation_profile().policy.fast_window_us,
        visible_depth: state.depth.levels(),
    };
    recorder.try_record(DatasetRecord::from_context(&observation));
    recorder.flush().unwrap();
    assert_eq!(recorder.status().queue.drops, 0);
    drop(recorder);
    let path = root.join(id.as_str());
    let integrity = crate::verify_capture_run(&path);
    assert!(integrity.complete, "COHORT base: {:?}", integrity.reason);
    assert_eq!(integrity.verified_rows, 5);
    assert_eq!(integrity.book_checksum, Some(state.checksum));
    assert_eq!(integrity.accepted_sequence, Some(1001));
    (id, path)
}
