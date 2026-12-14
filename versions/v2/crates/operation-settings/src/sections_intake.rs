//! Intake section: when the market-data intake stops being trusted.
//! Every time is in microseconds, the canonical internal unit.
use crate::OperationCandidate;

section! {
    /// Reliability bounds of the public market-data intake.
    IntakeSettings, "intake" {
        /// Longest silence of the depth stream before its route is restarted.
        depth_silence_us: u64 = 5_000_000,
        /// Longest silence of aggregated trades; `0` leaves the stream unwatched.
        trades_silence_us: u64 = 30_000_000,
        /// Longest silence of mark price; `0` leaves the stream unwatched.
        mark_price_silence_us: u64 = 10_000_000,
        /// Age of the last depth update after which a valid book is stale.
        book_stale_after_us: u64 = 3_000_000,
        /// Longest time an event waits for an earlier one from another stream.
        merge_max_hold_us: u64 = 250_000,
        /// Accepted event contexts held by the optional merge, bounded to 16..=4096.
        merge_capacity: usize = 4_096,
    }
}

/// `0` in a silence key means "this stream may be quiet": the one place where
/// that text convention becomes an explicit absence.
fn watched(limit_us: u64) -> Option<u64> {
    (limit_us > 0).then_some(limit_us)
}

impl IntakeSettings {
    /// Trades silence limit in microseconds; `None` when the stream is unwatched.
    pub fn trades_silence(&self) -> Option<u64> {
        watched(self.trades_silence_us)
    }

    /// Mark-price silence limit in microseconds; `None` when unwatched.
    pub fn mark_price_silence(&self) -> Option<u64> {
        watched(self.mark_price_silence_us)
    }
}

/// Depth ticks every 100 ms, so a bound under one second is noise.
const DEPTH_SILENCE_FLOOR_US: u64 = 1_000_000;
/// Mark price ticks every second, so its bound needs at least two periods.
const MARK_PRICE_SILENCE_FLOOR_US: u64 = 2_000_000;
/// No intake bound may let a dead stream or a frozen book pass for a minute.
const SILENCE_CEILING_US: u64 = 60_000_000;
const BOOK_STALE_FLOOR_US: u64 = 500_000;
const MERGE_HOLD_CEILING_US: u64 = 5_000_000;
const MERGE_CAPACITY_FLOOR: usize = 16;

impl OperationCandidate {
    /// The first intake key outside its admissible range.
    pub(crate) fn invalid_intake_key(&self) -> Option<&'static str> {
        let i = &self.intake;
        let unwatched_or = |limit: Option<u64>, floor: u64| {
            limit.is_none_or(|us| (floor..=SILENCE_CEILING_US).contains(&us))
        };
        let checks = [
            (
                "intake.depth_silence_us",
                (DEPTH_SILENCE_FLOOR_US..=SILENCE_CEILING_US).contains(&i.depth_silence_us),
            ),
            (
                "intake.trades_silence_us",
                unwatched_or(i.trades_silence(), DEPTH_SILENCE_FLOOR_US),
            ),
            (
                "intake.mark_price_silence_us",
                unwatched_or(i.mark_price_silence(), MARK_PRICE_SILENCE_FLOOR_US),
            ),
            (
                "intake.book_stale_after_us",
                (BOOK_STALE_FLOOR_US..=i.depth_silence_us).contains(&i.book_stale_after_us),
            ),
            (
                "intake.merge_max_hold_us",
                (1..=MERGE_HOLD_CEILING_US).contains(&i.merge_max_hold_us),
            ),
            (
                "intake.merge_capacity",
                (MERGE_CAPACITY_FLOOR..=4096).contains(&i.merge_capacity),
            ),
        ];
        checks.iter().find(|(_, valid)| !valid).map(|(key, _)| *key)
    }
}
