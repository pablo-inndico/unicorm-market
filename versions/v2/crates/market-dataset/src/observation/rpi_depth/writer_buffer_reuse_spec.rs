//! Successful native publication reuses storage without changing persisted bytes.
use super::*;
use crate::{
    RpiDepthRecord, RpiDepthRecorderConfig, encode_rpi_depth_segment, read_rpi_depth_capture,
};
use v2_market_observation::{RpiDepthLossCause, RpiDepthLossLineage};
use v2_runtime_core::{SettingsCandidate, SettingsPort};

struct Root(PathBuf);
impl Root {
    fn new(label: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("v2-rpi-reuse-{label}-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
fn record(n: u64) -> RpiDepthRecord {
    RpiDepthRecord::Loss(RpiDepthLossLineage {
        cause: RpiDepthLossCause::InvalidSnapshot,
        expected_previous_u: None,
        observed_pu: None,
        observed_first_u: None,
        observed_final_u: None,
        snapshot_update_id: Some(100 + n),
        source_generation: 1,
        apply_ordinal: n,
        transport_receive_time_us: 1000 + n,
        admission_time_us: 1010 + n,
    })
}
fn state() -> RecorderState {
    RecorderState::new(RpiDepthRecorderConfig {
        item_capacity: 512,
        byte_capacity: 1024 * 1024,
        segment_max_bytes: 64 * 1024,
        retention_segments: 2,
        loss_lineage_capacity: 8,
    })
}
fn push(active: &mut ActiveSegment, state: &RecorderState, record: &RpiDepthRecord, time: u64) {
    let row = super::super::encode_rpi_depth_row(record).unwrap();
    let charge = row.capacity() + std::mem::size_of::<RecorderMessage>() + 4;
    assert!(state.reserve(charge).is_ok());
    active
        .push(
            RecorderMessage {
                row,
                charge,
                admission_time_us: time,
                flush_before: false,
            },
            state.config().segment_max_bytes,
        )
        .unwrap();
}

#[test]
fn native_successful_flush_reuses_warmed_buffer_and_preserves_exact_capture() {
    let root = Root::new("success");
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let base = BaseCaptureRunId::new("buffer-reuse".to_owned()).unwrap();
    let family = manifest::family_root(&root.0, settings.revision(), settings.fingerprint(), &base);
    let run_id = "run-buffer-reuse";
    let run = family.join(run_id);
    fs::create_dir_all(&run).unwrap();
    let state = state();
    let mut active = ActiveSegment::new(state.config().segment_max_bytes);
    let mut retained = VecDeque::new();
    let mut segment_id = 0;
    let mut warmed = None;
    let mut all = Vec::new();
    let mut total = 0;
    for (cycle, count) in [256, 2, 3, 1].into_iter().enumerate() {
        let records: Vec<_> = (0..count)
            .map(|i| record((cycle * 1000 + i) as u64))
            .collect();
        for (i, record) in records.iter().enumerate() {
            push(
                &mut active,
                &state,
                record,
                1010 + (cycle * 1000 + i) as u64,
            );
        }
        let expected =
            encode_rpi_depth_segment(&records, state.config().segment_max_bytes).unwrap();
        assert_eq!(active.bytes, expected);
        assert_eq!(
            u32::from_le_bytes(active.bytes[12..16].try_into().unwrap()) as usize,
            count
        );
        if cycle == 0 {
            assert!(
                active.bytes.capacity() > 256,
                "configured buffer must exceed header capacity"
            );
            warmed = Some((active.bytes.capacity(), active.bytes.as_ptr() as usize));
        }
        flush(
            &run,
            run_id,
            &base,
            &settings,
            &state,
            &mut active,
            &mut retained,
            &mut segment_id,
            None,
        )
        .unwrap();
        let artifact = retained.back().unwrap();
        assert_eq!(
            fs::read(&artifact.data).unwrap(),
            expected,
            "published bytes differ"
        );
        assert_eq!(
            (active.rows, active.charge, active.minimum, active.maximum),
            (0, 0, 0, 0)
        );
        assert_eq!(active.bytes.len(), 16);
        assert_eq!(&active.bytes[..12], &expected[..12]);
        assert_eq!(&active.bytes[12..16], &[0; 4]);
        total += count as u64;
        let status = state.status(true);
        assert_eq!(
            (status.depth, status.retained_bytes, status.records),
            (0, 0, total)
        );
        all.push(records);
        assert_eq!(
            (active.bytes.capacity(), active.bytes.as_ptr() as usize),
            warmed.unwrap(),
            "successful flush must retain its warmed allocation"
        );
    }
    write_completion(
        &run,
        run_id,
        &base,
        settings.revision(),
        settings.fingerprint(),
        &retained,
        true,
        state.take_losses().unwrap(),
        state.lineage_overflow(),
        None,
    )
    .unwrap();
    let capture =
        read_rpi_depth_capture(&root.0, &base, settings.revision(), settings.fingerprint())
            .unwrap();
    let expected: Vec<_> = all.into_iter().skip(2).flatten().collect();
    assert_eq!(capture.records, expected);
    assert_eq!(capture.segment_count, 2);
    assert!(
        capture.retention_truncated && capture.losses.is_empty() && capture.lineage_overflow == 0
    );
    assert_eq!(fs::read_dir(&run).unwrap().count(), 5);
    println!(
        "RPI_BUFFER_REUSE successful_flushes=4 exact_published_bytes=true retained_rows=4 retained_segments=2 capacity={} same_allocation=true latency_unqualified=true",
        warmed.unwrap().0
    );
}

#[test]
fn failed_flush_preserves_unpublished_buffer_and_charges() {
    let root = Root::new("failure");
    let blocked = root.0.join("not-a-directory");
    fs::write(&blocked, b"owned failure fixture").unwrap();
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let base = BaseCaptureRunId::new("buffer-failure".to_owned()).unwrap();
    let state = state();
    let mut active = ActiveSegment::new(state.config().segment_max_bytes);
    push(&mut active, &state, &record(1), 42);
    let bytes = active.bytes.clone();
    let before = (
        active.rows,
        active.charge,
        active.minimum,
        active.maximum,
        active.bytes.capacity(),
        active.bytes.as_ptr() as usize,
    );
    let mut retained = VecDeque::new();
    assert!(
        flush(
            &blocked,
            "run-failure",
            &base,
            &settings,
            &state,
            &mut active,
            &mut retained,
            &mut 0,
            None
        )
        .is_err()
    );
    assert_eq!(active.bytes, bytes);
    assert_eq!(
        (
            active.rows,
            active.charge,
            active.minimum,
            active.maximum,
            active.bytes.capacity(),
            active.bytes.as_ptr() as usize
        ),
        before
    );
    let status = state.status(true);
    assert_eq!(
        (status.depth, status.retained_bytes, status.records),
        (1, before.1, 0)
    );
    assert!(retained.is_empty());
}
