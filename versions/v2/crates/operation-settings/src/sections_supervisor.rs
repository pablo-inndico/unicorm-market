//! The supervisor of one shadow position (`entry-flow::supervisor`).
//! PROPOSED values, read from the shadow runs of 2026-12-14; not fitted.

bounded_section! {
    /// One shadow position at a time, managed until it closes.
    /// MEASUREMENT ONLY: nothing is offered to Risk or the venue.
    SupervisorSettings, "supervisor", {
        /// On: the first fusion side opens a shadow position while flat.
        enabled: bool = false => false..=true,
        /// A push is strong at this many times the median push rate of
        /// `rate_window_us`.
        push_multiple: f64 = 5.0 => 1.0..=100.0,
        /// Window the median push rate is read from.
        rate_window_us: u64 = 1_800_000_000 => 60_000_000..=14_400_000_000,
        /// Refill ratio at or above which the band ahead absorbed a push.
        absorb_refill: f64 = 1.0 => 0.0..=100.0,
        /// Least gain, in taker round trips, before an absorbed push in
        /// favor closes the position.
        take_cost_multiple: f64 = 1.6 => 0.0..=20.0,
        /// Least loss, in taker round trips, before a band behind that
        /// gives under a push against closes the position; a push against
        /// with no refill read (the price left the band) counts as giving.
        protect_cost_multiple: f64 = 0.8 => 0.0..=20.0,
        /// Emergency stop, in multiples of the volatility at the entry.
        stop_sigmas: f64 = 2.0 => 0.5..=10.0,
        /// The position is closed at the mark after this long.
        max_hold_us: u64 = 3_600_000_000 => 60_000_000..=14_400_000_000,
        /// On: an entry on an absorbed pullback (`entry-flow::pullback`)
        /// opens the position too while flat.
        from_pullback: bool = false => false..=true,
        /// No position opens for this long after one closed.
        cooldown_us: u64 = 120_000_000 => 0..=3_600_000_000,
        /// Notional the shadow position stands for, quote currency,
        /// leverage included: small, so a real one would barely touch
        /// the book.
        notional_quote: f64 = 100.0 => 1.0..=1_000_000.0
    }
}
