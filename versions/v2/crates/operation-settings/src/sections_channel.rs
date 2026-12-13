//! The local channel (`entry-signals::channel`) and how the flow uses it:
//! its edges as barriers (`entry-flow::structure`) and a resting entry at
//! the touch (`entry-flow::chain`). PROPOSED hypothesis values, fixed
//! before measurement (OpenSpec `channel-aware-entry`).

bounded_section! {
    /// Local channel over the thesis window of the ladder.
    ChannelSettings, "channel", {
        /// Off: no channel is read, no piece votes, no entry rests, and
        /// every record is what it was without this section.
        enabled: bool = false => false..=true,
        /// Narrowest channel, high to low, in bps of its low.
        min_width_bps: f64 = 12.0 => 1.0..=1_000.0,
        /// Edge band as a share of the width.
        edge_fraction: f64 = 0.15 => 0.0..=0.5,
        /// Narrowest edge band, in bps.
        min_edge_bps: f64 = 1.0 => 0.0..=100.0,
        /// Touches each edge needs, separated by a crossing of the midline.
        min_touches: usize = 2 => 1..=20,
        /// The width at most this share of the window before it is a
        /// squeeze: a channel that narrows is not faded.
        squeeze_ratio: f64 = 0.5 => 0.05..=1.0,
        /// How long ago the window that a break is measured against ended.
        break_lookback_us: u64 = 60_000_000 => 1_000_000..=600_000_000,
        /// The outer channel spans this many thesis windows.
        outer_windows: usize = 4 => 2..=16,
        /// Fused strength toward the trade from which a target may pass
        /// the far edge: the edge is giving way.
        breakout_strength: f64 = 0.6 => 0.0..=1.0,
        /// Least net quote a rebound must leave at its target after every
        /// cost (operator, 2026-12-13: "minimo en ganancia sea 0.2 usd").
        /// It replaces the fixed reward to risk for rebounds: Entry Risk
        /// weighs target against stop with the measured frequencies.
        min_net_target_quote: f64 = 0.2 => 0.0..=1_000.0,
        /// How long a resting entry at the touch waits to be traded through.
        rest_us: u64 = 120_000_000 => 1_000_000..=600_000_000,
        /// Volatility of the last 60 s over the outer window's from which
        /// the moment is hot.
        burst_ratio: f64 = 2.0 => 1.0..=20.0,
        /// Scheduled hot windows, minutes of the UTC day, start inclusive,
        /// end exclusive. Defaults cover the US cash open and close in
        /// both daylight-saving offsets.
        hot_open_start_min: u32 = 800 => 0..=1_440,
        hot_open_end_min: u32 = 890 => 0..=1_440,
        hot_close_start_min: u32 = 1_190 => 0..=1_440,
        hot_close_end_min: u32 = 1_280 => 0..=1_440
    }
}

impl ChannelSettings {
    /// Whether the minute of the UTC day `minute` lies in a scheduled hot
    /// window.
    #[must_use]
    pub fn scheduled_hot(&self, minute: u32) -> bool {
        let inside = |start: u32, end: u32| start <= minute && minute < end;
        inside(self.hot_open_start_min, self.hot_open_end_min)
            || inside(self.hot_close_start_min, self.hot_close_end_min)
    }
}
