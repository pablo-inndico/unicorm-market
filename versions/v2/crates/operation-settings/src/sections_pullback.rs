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
        /// A push is strong at this many times the median push rate of
        /// `rate_window_us`.
        push_multiple: f64 = 3.0 => 1.0..=100.0,
        /// Window the median push rate is read from.
        rate_window_us: u64 = 1_800_000_000 => 60_000_000..=14_400_000_000,
        /// Refill ratio at or above which the support absorbed the pullback.
        absorb_refill: f64 = 1.0 => 0.0..=100.0
    }
}
