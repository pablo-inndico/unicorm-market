use std::{fs, sync::Arc};

use v2_market_dataset::{AsyncDatasetRecorder, DatasetRecord, verify_capture_run};
use v2_runtime_core::{
    BookDepth, BookValidity, DepthDelta, DepthSnapshot, EvidenceSnapshot, ExactBookLevel,
    InstrumentGrid, MarketApplyOutcome, MarketEvent, MarketEvidenceStage, PriceTicks, QuantityLots,
    SessionRuntime, SettingsCandidate, SettingsPort, TradeEvent,
};

use crate::evidence_pipeline::{EvidencePipeline, EvidenceWorkItem};

#[test]
fn adversarial_integrity_chain_recovers_without_mutating_prior_capture() {
    let settings = SettingsPort::new();
    let mut first_candidate = SettingsCandidate::minimal("BTCUSDT");
    first_candidate.dataset_policy.queue_capacity = 1;
    first_candidate.dataset_policy.segment_rows = 100;
    let first_settings = settings.apply(first_candidate).unwrap();
    let mut runtime = SessionRuntime::new(settings.clone(), 1);
    let first_snapshot = depth_snapshot(1, 100, 5_000_000);
    assert_eq!(
        runtime
            .accept_market_input(&MarketEvent::DepthSnapshot(first_snapshot.clone()))
            .unwrap(),
        MarketApplyOutcome::Accepted
    );

    let mutation = depth_mutation(1, 101, 5_000_100);
    assert_eq!(
        runtime
            .accept_market_input(&MarketEvent::Depth(mutation.clone()))
            .unwrap(),
        MarketApplyOutcome::Accepted
    );
    let mutated = runtime.market_snapshot();
    assert_eq!(mutated.retained_bid_levels, 1_000);
    assert_ne!(mutated.exact_bids[0].price, PriceTicks(2_000_000));
    assert_ne!(
        runtime
            .accept_market_input(&MarketEvent::Depth(mutation.clone()))
            .unwrap(),
        MarketApplyOutcome::Accepted
    );

    assert!(runtime.invalidate_depth_source("injected bounded-queue loss"));
    assert_eq!(
        runtime.market_snapshot().validity,
        BookValidity::GapDetected
    );
    assert_ne!(
        runtime
            .accept_market_input(&MarketEvent::DepthSnapshot(depth_snapshot(
                1, 150, 5_000_200,
            )))
            .unwrap(),
        MarketApplyOutcome::Accepted
    );
    let recovered_snapshot = depth_snapshot(2, 200, 5_000_300);
    assert_eq!(
        runtime
            .accept_market_input(&MarketEvent::DepthSnapshot(recovered_snapshot.clone()))
            .unwrap(),
        MarketApplyOutcome::Accepted
    );
    assert_eq!(runtime.market_snapshot().source_generation, 2);

    assert!(runtime.sample_context_at(5_000_000));
    assert!(runtime.sample_context_at(15_000_000));
    assert!(runtime.context_snapshot().missing_samples > 0);

    for index in 0..2_000_u64 {
        let event = MarketEvent::Trade(TradeEvent {
            symbol: "BTCUSDT".to_owned(),
            trade_id: index + 1,
            price: 100.0,
            quantity: 1.0,
            exchange_time_us: 15_000_001 + index,
            received_time_us: 15_000_001 + index,
        });
        assert_eq!(
            runtime.accept_market_input(&event).unwrap(),
            MarketApplyOutcome::Accepted
        );
        runtime.supervise_open_positions_at(15_000_001 + index);
    }
    assert_eq!(runtime.supervision().ticks, 2_000);

    let evidence = EvidencePipeline::start(1);
    let item = EvidenceWorkItem {
        event: MarketEvent::Depth(mutation.clone()),
        market: runtime.market_snapshot(),
        context: runtime.context_snapshot(),
        settings: Arc::clone(&first_settings),
    };
    for _ in 0..20_000 {
        evidence.try_publish(item.clone());
    }
    assert!(evidence.status().queue.drops > 0);

    let root =
        std::env::temp_dir().join(format!("v2-adversarial-integrity-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let first_recorder =
        AsyncDatasetRecorder::start(Arc::clone(&first_settings), root.clone()).unwrap();
    first_recorder.try_record(DatasetRecord::from_attributed_market_event(
        &MarketEvent::DepthSnapshot(first_snapshot),
        &first_settings,
    ));
    first_recorder.try_record(DatasetRecord::from_attributed_market_event(
        &MarketEvent::Trade(TradeEvent {
            symbol: "BTCUSDT".to_owned(),
            trade_id: 1,
            price: 100.0,
            quantity: 1.0,
            exchange_time_us: 5_000_050,
            received_time_us: 5_000_050,
        }),
        &first_settings,
    ));
    first_recorder.try_record(DatasetRecord::from_attributed_market_event(
        &MarketEvent::Depth(mutation),
        &first_settings,
    ));
    let pressure_row = DatasetRecord::from_evidence(&EvidenceSnapshot::unavailable());
    for _ in 0..20_000 {
        first_recorder.try_record(pressure_row.clone());
    }
    first_recorder.flush().unwrap();
    let first_status = first_recorder.status();
    assert!(first_status.queue.drops > 0);
    let first_id = first_status.capture_run_id;
    let first_segment = root
        .join(&first_id)
        .join("segment-00000000000000000001.parquet");
    let first_bytes = fs::read(&first_segment).unwrap();
    drop(first_recorder);

    let mut second_candidate = SettingsCandidate::minimal("BTCUSDT");
    second_candidate.book_depth = BookDepth::L20;
    second_candidate.dataset_policy.queue_capacity = 64;
    second_candidate.dataset_policy.segment_rows = 8;
    let second_settings = settings.apply(second_candidate).unwrap();
    let second_recorder =
        AsyncDatasetRecorder::start(Arc::clone(&second_settings), root.clone()).unwrap();
    second_recorder.try_record(DatasetRecord::from_attributed_market_event(
        &MarketEvent::DepthSnapshot(recovered_snapshot),
        &second_settings,
    ));
    let mut second_evidence =
        MarketEvidenceStage::from_settings(Some(Arc::clone(&second_settings)));
    let recovered_event = MarketEvent::DepthSnapshot(depth_snapshot(2, 200, 5_000_300));
    second_evidence.apply(
        &recovered_event,
        &runtime.market_snapshot(),
        &runtime.context_snapshot(),
    );
    second_recorder.try_record(DatasetRecord::from_replayable_evidence(
        second_evidence.snapshot(),
        second_evidence.replay_policy(),
        &runtime.context_snapshot(),
    ));
    second_recorder.flush().unwrap();
    let second_id = second_recorder.status().capture_run_id;
    assert_ne!(first_id, second_id);
    assert_eq!(first_bytes, fs::read(first_segment).unwrap());
    drop(second_recorder);
    let second_integrity = verify_capture_run(&root.join(&second_id));
    assert!(second_integrity.complete, "{:?}", second_integrity.reason);
    assert_eq!(second_integrity.source_generation, Some(2));
    assert_eq!(second_integrity.accepted_sequence, Some(200));
    let _ = fs::remove_dir_all(root);
}

fn depth_snapshot(generation: u64, sequence: u64, time_us: u64) -> DepthSnapshot {
    let grid = InstrumentGrid::decimal_atoms();
    DepthSnapshot {
        symbol: "BTCUSDT".to_owned(),
        last_update_id: sequence,
        source_generation: generation,
        grid,
        bids: (0..1_000)
            .map(|offset| ExactBookLevel {
                price: PriceTicks(2_000_000 - offset),
                quantity: QuantityLots(1),
            })
            .collect(),
        asks: (0..1_000)
            .map(|offset| ExactBookLevel {
                price: PriceTicks(2_000_001 + offset),
                quantity: QuantityLots(1),
            })
            .collect(),
        exchange_time_us: time_us,
        received_time_us: time_us,
    }
}

fn depth_mutation(generation: u64, sequence: u64, time_us: u64) -> DepthDelta {
    DepthDelta {
        symbol: "BTCUSDT".to_owned(),
        first_update_id: 99,
        final_update_id: sequence,
        previous_final_update_id: Some(90),
        source_generation: generation,
        grid: InstrumentGrid::decimal_atoms(),
        bids: vec![
            ExactBookLevel {
                price: PriceTicks(2_000_000),
                quantity: QuantityLots(0),
            },
            ExactBookLevel {
                price: PriceTicks(1_998_999),
                quantity: QuantityLots(1),
            },
        ],
        asks: vec![],
        exchange_time_us: time_us,
        received_time_us: time_us,
    }
}
