//! Admission plus continuity, not native throughput or physical persistence proof.
use super::*;
use crate::{
    continuity::{SequenceCursor, loss_ranges},
    recorder_worker::SegmentBuffer,
    recorder_worker_support::append_loss_overflow,
};
use v2_runtime_core::{DepthDelta, InstrumentGrid, MarketEvent, SharedSettingsSnapshot};

fn depth(settings: &SharedSettingsSnapshot, sequence: u64) -> DatasetRecord {
    DatasetRecord::from_attributed_market_event(
        &MarketEvent::Depth(DepthDelta {
            symbol: settings.pair().as_str().to_owned(),
            first_update_id: sequence,
            final_update_id: sequence,
            previous_final_update_id: Some(sequence - 1),
            source_generation: 7,
            grid: InstrumentGrid::decimal_atoms(),
            bids: vec![],
            asks: vec![],
            exchange_time_us: 1000 + sequence,
            received_time_us: 1005 + sequence,
        }),
        settings,
    )
}

fn exercise(physical_capacity: usize, exact: bool) {
    let fixture = Fixture::new(physical_capacity);
    let settings = fixture.recorder().settings_snapshot().unwrap();
    let mut segment = SegmentBuffer::with_instrument(
        8,
        settings.revision(),
        settings.fingerprint(),
        settings.pair().as_str().into(),
    );
    let before = depth(&settings, 104);
    let lost = depth(&settings, 105);
    let after = depth(&settings, 106);
    let mut cursor = SequenceCursor::default();
    assert!(loss_ranges(std::slice::from_ref(&before), &mut cursor).is_empty());
    fixture.occupy();
    fixture.recorder().try_record(lost.clone());
    assert!(matches!(fixture.pop(), RecorderCommand::Record(..)));
    if exact {
        let RecorderCommand::Loss(marker, _) = fixture.pop() else {
            panic!("missing exact loss marker")
        };
        assert_eq!(
            *marker,
            DatasetRecord::loss_marker_from_record(&lost, "recorder-handoff", 1)
        );
        segment.push(*marker, Instant::now());
    }
    assert!(fixture.receive.try_recv().is_err());
    append_loss_overflow(&mut segment, &fixture.recorder().loss_overflows);
    let recorded: u64 = segment
        .rows
        .iter()
        .filter(|r| r.loss_stage.as_deref() == Some("recorder-handoff"))
        .map(|r| r.loss_count)
        .sum();
    let overflow: u64 = segment
        .rows
        .iter()
        .filter(|r| r.loss_stage.as_deref() == Some("recorder-loss-lineage-overflow"))
        .map(|r| r.loss_count)
        .sum();
    let dropped = fixture.recorder().drops.load(Ordering::Relaxed);
    assert_eq!(
        (dropped, recorded, overflow),
        if exact { (1, 1, 0) } else { (1, 0, 1) }
    );
    assert_eq!(dropped, recorded + overflow);
    segment.push(after, Instant::now());
    let gaps = loss_ranges(&segment.rows, &mut cursor);
    let gap = gaps.iter().find(|r| r.stage == "source-sequence").unwrap();
    assert_eq!(
        (gap.after_sequence, gap.before_sequence, gap.count),
        (104, 106, 1)
    );
    let covered = segment.rows.iter().any(|r| {
        r.loss_count > 0
            && r.source == gap.source
            && r.instrument == gap.instrument
            && r.event_family == gap.event_family
            && r.source_generation == gap.source_generation
            && r.sequence_first <= 105
            && r.sequence >= 105
    });
    assert_eq!(
        covered, exact,
        "aggregate reconciliation cannot invent exact source coverage"
    );
    println!(
        "DEPTH105_ADMISSION D={dropped} L={recorded} O={overflow} exact_coverage={covered} physical_capacity={physical_capacity}"
    );
}

#[test]
fn scalar_overflow_reconciles_but_cannot_explain_depth105() {
    exercise(1, false);
}

#[test]
fn retained_exact_marker_explains_depth105_without_overflow() {
    exercise(2, true);
}
