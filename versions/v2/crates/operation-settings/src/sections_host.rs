//! Settings of the direction host: whether it measures at all and how it
//! reads the accepted snapshots. Every default is a hypothesis.
use std::fmt;
use std::str::FromStr;

/// What the direction host does. There is no acting mode.
#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub enum DirectionMode {
    /// Nothing is read and nothing is produced.
    #[default]
    Off,
    /// Measurements are produced and recorded; nothing acts on them.
    Measure,
}

impl fmt::Debug for DirectionMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Off => "off",
            Self::Measure => "measure",
        })
    }
}

impl FromStr for DirectionMode {
    type Err = ();
    fn from_str(text: &str) -> Result<Self, ()> {
        match text {
            "off" => Ok(Self::Off),
            "measure" => Ok(Self::Measure),
            _ => Err(()),
        }
    }
}

section! {
    /// Direction host (`direction-host`).
    DirectionHostSettings, "direction" {
        mode: DirectionMode = DirectionMode::Off,
        /// Width of one price band of the zone map.
        band_width_bps: f64 = 5.0,
        /// Decisions the log keeps for the scoreboard.
        log_capacity: usize = 4_096,
        /// Cadence of the rolling samples, on the exchange clock.
        grid_step_us: u64 = 1_000_000,
        /// Rolling samples kept; with the step it bounds the longest window.
        grid_capacity: usize = 6_000,
        /// Aggressor event times kept per side for the fitted excitation.
        event_capacity: usize = 8_192,
        /// Price bands whose traded and liquidated notional is remembered.
        band_capacity: usize = 512,
        /// Share of a window that samples must cover before it is read.
        min_coverage: f64 = 0.9,
    }
}

impl DirectionHostSettings {
    pub(crate) fn invalid_scale_key(&self) -> Option<&'static str> {
        None
    }
    pub(crate) fn invalid_extra_key(&self) -> Option<&'static str> {
        if !(0.1..=1_000.0).contains(&self.band_width_bps) {
            Some("direction.band_width_bps")
        } else if !(16..=1_000_000).contains(&self.log_capacity) {
            Some("direction.log_capacity")
        } else if !(100_000..=60_000_000).contains(&self.grid_step_us) {
            Some("direction.grid_step_us")
        } else if !(64..=200_000).contains(&self.grid_capacity) {
            Some("direction.grid_capacity")
        } else if !(64..=1_000_000).contains(&self.event_capacity) {
            Some("direction.event_capacity")
        } else if !(8..=65_536).contains(&self.band_capacity) {
            Some("direction.band_capacity")
        } else if !(0.1..=1.0).contains(&self.min_coverage) {
            Some("direction.min_coverage")
        } else {
            None
        }
    }
}

section! {
    /// Limits on optional per-run measurement storage and live report work.
    RetentionSettings, "retention" {
        window_us: u64 = 21_600_000_000,
        run_bytes: u64 = 536_870_912,
        report_rows: usize = 8_192,
    }
}
