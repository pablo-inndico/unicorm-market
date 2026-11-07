use v2_runtime_core::{LatencyDistribution, LatencyWindow, QueueSnapshot};

#[derive(Clone, Debug, PartialEq)]
pub struct DatasetRecorderStatus {
    pub queue: QueueSnapshot,
    pub segments: u64,
    pub records: u64,
    pub incomplete_segments: u64,
    pub recorder_lag_us: u64,
    pub recorder_latency: LatencyDistribution,
    pub segment_write_latency: LatencyDistribution,
    pub manifest_write_latency: LatencyDistribution,
    pub last_segment_bytes: u64,
    pub last_error: Option<String>,
    pub source_revision: u64,
    pub source_fingerprint: u64,
    pub capture_run_id: String,
    pub active_segment_id: u64,
    pub manifest_complete: bool,
}

pub(crate) struct WorkerStatus {
    pub(crate) segments: u64,
    pub(crate) records: u64,
    pub(crate) incomplete_segments: u64,
    pub(crate) recorder_lag_us: u64,
    pub(crate) recorder_latency: LatencyWindow,
    pub(crate) segment_write_latency: LatencyWindow,
    pub(crate) manifest_write_latency: LatencyWindow,
    pub(crate) last_segment_bytes: u64,
    pub(crate) last_error: Option<String>,
    pub(crate) active_segment_id: u64,
    pub(crate) manifest_complete: bool,
}

impl WorkerStatus {
    pub(crate) fn new() -> Self {
        Self {
            segments: 0,
            records: 0,
            incomplete_segments: 0,
            recorder_lag_us: 0,
            recorder_latency: LatencyWindow::new(512),
            segment_write_latency: LatencyWindow::new(512),
            manifest_write_latency: LatencyWindow::new(512),
            last_segment_bytes: 0,
            last_error: None,
            active_segment_id: 1,
            manifest_complete: false,
        }
    }
}
