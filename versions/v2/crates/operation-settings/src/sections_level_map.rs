//! The level map (`direction-host::level_map`, `direction-host::pulled`).
//! PROPOSED values, fixed on 2026-12-14 before any run measured them.

bounded_section! {
    /// Every floor and ceiling of the day with how it was tested, and the
    /// depth withdrawn near the price. MEASUREMENT ONLY.
    LevelMapSettings, "level_map", {
        /// Bands on each side of the traded band whose withdrawn depth is
        /// counted as pulled.
        pull_reach_bands: u64 = 3 => 1..=50,
        /// A band is significant when its absorbed notional is at or above
        /// this quantile of the remembered bands.
        significant_quantile: f64 = 0.8 => 0.0..=1.0,
        /// A visit past a channel bound that comes back inside within this
        /// long is an overshoot.
        return_us: u64 = 120_000_000 => 1_000_000..=3_600_000_000,
        /// The channel's width is compared with the one this long ago.
        window_us: u64 = 1_800_000_000 => 60_000_000..=14_400_000_000
    }
}
