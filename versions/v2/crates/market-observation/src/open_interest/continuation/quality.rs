use crate::{CurrentOpenInterestQuality, HistoricalOpenInterestDatasetStatus, LimitationSet};

pub(super) fn known(value: LimitationSet) -> bool {
    value.iter().count() == value.len()
}

pub(super) fn current(value: CurrentOpenInterestQuality, boundary_us: u64) -> bool {
    // The frozen single-producer poller reserves BEFORE try_send and publishes
    // capped high-water AFTER success. Its consumer samples depth/high-water
    // separately outside poll(), so raw depth can exceed capacity by one and
    // high-water can lag. This is NOT persisted source-quality validation.
    let queue_valid = if value.queue_capacity == 0 {
        value.queue_depth == 0 && value.queue_high_water == 0
    } else {
        value.queue_depth <= value.queue_capacity.saturating_add(1)
            && value.queue_high_water <= value.queue_capacity
    };
    queue_valid
        && value.observed_cadence_us != Some(0)
        && value.last_sample_us <= boundary_us
        && known(value.limitations)
}

pub(super) fn history(value: HistoricalOpenInterestDatasetStatus, boundary_us: u64) -> bool {
    // Counts and cached enablement/readiness are independent scoped metadata.
    // Age/backoff/cadence are durations, NOT Unix timestamps to compare to cut.
    value.source_queue_depth <= value.source_queue_high_water
        && value.observed_cadence_us != Some(0)
        && value.last_receive_time_us <= boundary_us
        && known(value.limitations)
        && known(value.source_limitations)
}
