//! Entry on a pullback the support absorbs (`entry-flow::pullback`).
//! PROPOSED values, set before any run measured them.

bounded_section! {
    /// When the thesis contradicts the context, wait for the pullback
    /// toward the context's support and enter with the context if the
    /// support absorbs it. MEASUREMENT ONLY.
    PullbackSettings, "pullback", {
        /// On: a contradicted thesis opens an intention on the context's side.
        enabled: bool = false => false..=true,
        /// How long the intention waits for the pullback.
        wait_us: u64 = 300_000_000 => 10_000_000..=3_600_000_000,
        /// A push is strong at or above this quantile of the push rates
        /// of `rate_window_us` (0.9: the largest tenth of the window).
        push_quantile: f64 = 0.9 => 0.5..=1.0,
        /// Window the push rates are read from.
        rate_window_us: u64 = 1_800_000_000 => 60_000_000..=14_400_000_000,
        /// Refill ratio at or above which the support absorbed the pullback.
        absorb_refill: f64 = 1.0 => 0.0..=100.0,
        /// How far back the wall ahead is read: a strong push toward it
        /// that a band beyond the entry band absorbed in this window,
        /// larger than the pullback the support absorbed, holds the entry
        /// back.
        ahead_window_us: u64 = 600_000_000 => 1_000_000..=1_800_000_000,
        /// Least room to the nearest zone ahead, in taker round trips: a
        /// zone closer than the take-profit leaves nothing to win.
        min_room_cost_multiple: f64 = 1.6 => 0.0..=20.0
    }
}
