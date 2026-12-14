//! Waiting at the wall (`entry-flow::wall`): a fusion side is an intention
//! that waits for the first strong push its way into the band ahead.
//! PROPOSED values, read from the shadow runs of 2026-12-13/14.

bounded_section! {
    /// The wall test of an intention. MEASUREMENT ONLY.
    WallSettings, "wall", {
        /// On: every fusion side opens an intention and its outcome is
        /// followed; nothing is offered to Risk.
        enabled: bool = false => false..=true,
        /// How long an intention waits for a strong push.
        wait_us: u64 = 300_000_000 => 10_000_000..=3_600_000_000,
        /// A push is strong at this many times the median push rate of
        /// `rate_window_us`.
        push_multiple: f64 = 5.0 => 1.0..=100.0,
        /// Window the median push rate is read from.
        rate_window_us: u64 = 1_800_000_000 => 60_000_000..=14_400_000_000,
        /// Refill ratio at or above which the band absorbed the push.
        absorb_refill: f64 = 1.0 => 0.0..=100.0,
        /// On: a thesis side the context contradicts opens an intention.
        from_thesis: bool = false => false..=true,
        /// On: a strong push decides by itself, once per side per wait.
        from_push: bool = false => false..=true,
        /// The least target of the exit at the zone ahead, as a multiple
        /// of the taker round trip (`2 x execution.taker_fee_bps`).
        exit_cost_multiple: f64 = 1.5 => 0.0..=20.0
    }
}
