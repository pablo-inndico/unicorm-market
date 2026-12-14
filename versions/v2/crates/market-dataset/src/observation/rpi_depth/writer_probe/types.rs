//! Fixed dev-only measurement vocabulary. Wall time is not CPU attribution.

/// Actual worker stages; retention counts passes, including passes without expiry.
#[derive(Clone, Copy, Debug)]
#[repr(usize)]
pub enum RpiDepthWriterStage {
    Segment,
    ManifestBuild,
    DataWrite,
    DataSync,
    DataPublish,
    ManifestWrite,
    ManifestSync,
    ManifestPublish,
    CompletionWrite,
    CompletionSync,
    CompletionPublish,
    Retention,
    Close,
}
impl RpiDepthWriterStage {
    /// Fixed stage order; this is a test-support interface, not a persisted schema.
    pub const ALL: [Self; 13] = [
        Self::Segment,
        Self::ManifestBuild,
        Self::DataWrite,
        Self::DataSync,
        Self::DataPublish,
        Self::ManifestWrite,
        Self::ManifestSync,
        Self::ManifestPublish,
        Self::CompletionWrite,
        Self::CompletionSync,
        Self::CompletionPublish,
        Self::Retention,
        Self::Close,
    ];
}

/// Scalar snapshot of one stage; reads can overlap a writer update.
#[derive(Clone, Copy, Debug)]
pub struct RpiDepthWriterStageSnapshot {
    pub started: u64,
    pub succeeded: u64,
    pub failed: u64,
    /// None means concurrent reads did not yield a consistent difference.
    pub inflight: Option<u64>,
    pub total_us: u64,
    /// None until at least one operation finishes, including a failed operation.
    pub max_us: Option<u64>,
}

/// Fixed-size provisional read; only an actual worker join establishes finality.
#[derive(Clone, Copy, Debug)]
pub struct RpiDepthWriterSnapshot {
    pub schema_version: u8,
    pub provisional: bool,
    pub elapsed_us_since_install: u64,
    pub attached_workers: u64,
    pub invalid: bool,
    pub stages: [RpiDepthWriterStageSnapshot; 13],
}
