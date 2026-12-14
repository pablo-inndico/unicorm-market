//! New inference policy only; sampled native population and finite clocks remain.
use super::*;
pub const CALENDAR_LIVE_STUDY_VERSION: &str = "adaptive-live-calendar-study-v3";
pub const CALENDAR_DEPENDENCE_VERSION: &str = "calendar-bartlett-dwb-v1";
pub const CALENDAR_BANDWIDTHS: [usize; 2] = [10, 20];
impl FrozenStudyProtocol {
    /// Explicit opt-in protocol; no v1/v2 outcome or admission is inherited.
    pub fn calendar_live_clock(
        settings: SharedSettingsSnapshot,
        start: UnixMicros,
        available_bytes: usize,
    ) -> Result<Arc<Self>, InputReason> {
        let mut p = Self::sampled_live_clock(settings, start, available_bytes)?;
        Arc::get_mut(&mut p).ok_or(InputReason::Capacity)?.version = CALENDAR_LIVE_STUDY_VERSION;
        Ok(p)
    }
    /// V2/v3 share native sampled Context validity; their inference remains distinct.
    pub fn uses_sampled_context(&self) -> bool {
        matches!(
            self.version,
            SAMPLED_LIVE_STUDY_VERSION | CALENDAR_LIVE_STUDY_VERSION
        )
    }
}
