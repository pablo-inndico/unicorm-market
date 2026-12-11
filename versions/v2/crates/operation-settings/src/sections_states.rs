//! Settings of the experimental fitted pieces. No value is validated.

piece_section! {
    /// Fitted Hawkes excitation (`pieces::hawkes`), EXPERIMENTAL: ratio.
    HawkesPieceSettings, "piece_hawkes", ceiling 1.0, {
        threshold = 0.2, saturation = 0.8, valid_for_us = 10_000_000,
        /// Events each side needs before a fit is stated.
        min_events: usize = 200 => 20..=100_000,
        /// Fixed number of EM steps of one fit.
        em_iterations: usize = 100 => 10..=2_000,
        /// Branching ratio below which a side is treated as not excited.
        min_branching: f64 = 0.15 => 0.0..=0.99,
        /// Stationarity bound: the fitted branching ratio never exceeds it.
        max_branching: f64 = 0.99 => 0.5..=0.999
    }
}
