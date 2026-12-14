//! The conviction (`entry-flow::conviction`) and the exposure that
//! follows it (`entry-flow::exposure`). PROPOSED values, fixed on
//! 2026-12-14 before any run measured them; thresholds are quantiles of
//! the conviction's own day, not fixed levels.

bounded_section! {
    /// Each reading against its own day, and their signed mean.
    ConvictionSettings, "conviction", {
        /// The day each reading is standardised against.
        window_us: u64 = 86_400_000_000 => 600_000_000..=604_800_000_000,
        /// One sample of each reading is kept this often.
        sample_us: u64 = 10_000_000 => 1_000_000..=600_000_000,
        /// Samples a reading needs before it counts.
        min_samples: u64 = 60 => 5..=100_000,
        /// Readings that must count for a conviction to be read.
        min_components: u64 = 8 => 1..=200,
        /// Slow readings are read by their change over this span.
        change_us: u64 = 600_000_000 => 10_000_000..=86_400_000_000
    }
}

bounded_section! {
    /// One shadow position whose size follows the conviction.
    /// MEASUREMENT ONLY: nothing is offered to the venue.
    ExposureSettings, "exposure", {
        /// On: the exposure manager runs the shadow position.
        enabled: bool = false => false..=true,
        /// Largest notional, quote currency, leverage included.
        cap_quote: f64 = 500.0 => 1.0..=1_000_000.0,
        /// Notional of one step.
        step_quote: f64 = 25.0 => 1.0..=1_000_000.0,
        /// A position opens when the conviction's size reaches this
        /// quantile of its day.
        enter_quantile: f64 = 0.9 => 0.5..=1.0,
        /// The full cap is reached at this quantile.
        full_quantile: f64 = 0.98 => 0.5..=1.0,
        /// The whole position closes when the conviction leans against its
        /// side by this many times the day's median conviction size.
        exit_multiple: f64 = 1.0 => 0.0..=10.0,
        /// No-trade band: the size changes only when its target is this
        /// share of the cap away from the size held.
        band_share: f64 = 0.4 => 0.0..=1.0,
        /// No open and no increase before the conviction has this much day.
        min_history_us: u64 = 7_200_000_000 => 0..=86_400_000_000,
        /// After a close, no position opens for this long.
        cooldown_us: u64 = 120_000_000 => 0..=3_600_000_000,
        /// Changes in size are at least this far apart.
        min_change_us: u64 = 120_000_000 => 0..=3_600_000_000,
        /// Span of the fast volatility window (`entry-flow::activity`).
        fast_us: u64 = 120_000_000 => 10_000_000..=3_600_000_000,
        /// An open or an increase needs the expected move over the barrier
        /// horizon to pay this many taker round trips.
        room_cost_multiple: f64 = 1.6 => 0.0..=100.0
    }
}
