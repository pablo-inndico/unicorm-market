//! Staleness as part of book validity, read from the immutable snapshot.
use crate::{BookValidity, DurationMicros, MarketStateSnapshot, UnixMicros};

/// Validity of `snapshot` as of `now_us`.
///
/// Definition: a `Valid` book whose last depth update was received more than
/// `stale_after_us` before `now_us` is `Stale`; any other validity is kept.
/// Both instants are on the local receive clock, the only clock that keeps
/// advancing when the exchange stops sending. A reading taken before the last
/// update is not stale.
#[must_use]
pub fn book_validity_at(
    snapshot: &MarketStateSnapshot,
    now_us: UnixMicros,
    stale_after_us: DurationMicros,
) -> BookValidity {
    let frozen = now_us.saturating_sub(snapshot.last_receive_time_us) > stale_after_us;
    match snapshot.validity {
        BookValidity::Valid if frozen => BookValidity::Stale,
        validity => validity,
    }
}

#[cfg(test)]
#[path = "book_freshness_spec.rs"]
mod spec;
