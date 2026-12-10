//! Explicit corrected population; legacy study authority is never inherited.
use super::*;
pub const SAMPLED_LIVE_STUDY_VERSION: &str = "adaptive-live-clock-sampled-study-v2";
impl FrozenStudyProtocol {
    /// Same finite numerical protocol, bound to owner-certified sampled Context.
    pub fn sampled_live_clock(
        settings: SharedSettingsSnapshot,
        start: UnixMicros,
        available_bytes: usize,
    ) -> Result<Arc<Self>, InputReason> {
        let mut p = Self::live_clock(settings, start, available_bytes)?;
        Arc::get_mut(&mut p).ok_or(InputReason::Capacity)?.version = SAMPLED_LIVE_STUDY_VERSION;
        Ok(p)
    }
}
