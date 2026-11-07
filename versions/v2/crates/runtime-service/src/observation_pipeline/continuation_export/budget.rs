//! Conservative requested-byte admission, not allocator/RSS acceptance.
use super::*;
use std::mem::size_of;
pub(super) const LIVE: usize = 256 * 1024;
#[cfg(test)]
pub(super) const HIGH: usize = 512 * 1024;
pub(super) fn check(
    settings: &SharedSettingsSnapshot,
    anchor: usize,
) -> Result<usize, &'static str> {
    let p = &settings.candidate().observation_policy;
    let capacity = if p.executed_trade_bridge {
        p.high_rate_queue_capacity.checked_mul(32)
    } else {
        Some(0)
    }
    .filter(|v| *v <= 262_144)
    .ok_or("unsupported export profile")?;
    if anchor > 4096 {
        return Err("unsupported export anchor");
    }
    let pages = capacity.div_ceil(128);
    // Six words per page covers the small Page/Arc block AND weak entry;
    // slot boxes are live-owner storage and never retained by export frames.
    let weak = pages
        .checked_mul(6 * size_of::<usize>())
        .and_then(|v| v.checked_add(128));
    let snapshot = settings
        .requested_allocation_bytes()
        .and_then(|v| v.checked_add(4 * size_of::<usize>()));
    let fixed = size_of::<Control>()
        + size_of::<session::Worker>()
        + size_of::<session::Session>()
        + size_of::<ParentCapture>()
        + 2 * (size_of::<TerminalOutcome>() + 2 * size_of::<usize>())
        + 3 * (size_of::<Intent>() + 2 * size_of::<usize>())
        + size_of::<Epoch>()
        + 4 * size_of::<usize>();
    let counts = [
        Some(fixed),
        Some(capacity.min(2048) * 32),
        weak,
        snapshot,
        // Current writer + its shared path + the prior terminal's distinct path.
        Some(3 * (4096 + 512)),
        Some(4 * 128 + 4096),
    ];
    let bytes = counts
        .into_iter()
        .try_fold(0usize, |sum, n| sum.checked_add(n?));
    bytes
        .filter(|n| *n <= LIVE)
        .ok_or("unsupported export requested-byte budget")
}
