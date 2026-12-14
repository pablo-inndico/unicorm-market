//! Context windows that follow the volatility (`direction-host::context_scale`).
//! PROPOSED values, set before any run measured them.

bounded_section! {
    /// Scales the three context windows of the ladder by how the recent
    /// one-minute volatility compares with the baseline one.
    ContextScaleSettings, "context_scale", {
        /// On: every decision reads the context over the scaled windows.
        enabled: bool = false => false..=true,
        /// Window of one-minute closes the recent volatility is read from;
        /// at least 31 minutes, the 30 returns `usual_move` needs.
        recent_us: u64 = 2_400_000_000 => 1_860_000_000..=14_400_000_000,
        /// Window of one-minute closes the baseline volatility is read from.
        reference_us: u64 = 14_400_000_000 => 3_600_000_000..=86_400_000_000,
        /// Least scale: the windows never shrink below this share.
        min_scale: f64 = 0.5 => 0.1..=1.0,
        /// Greatest scale; the longest window must stay inside the grid.
        max_scale: f64 = 1.2 => 1.0..=4.0,
        /// On: the thesis window is scaled by the same factor.
        thesis: bool = false => false..=true
    }
}
