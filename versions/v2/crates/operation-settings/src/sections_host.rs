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
        /// Receive-clock age after which a valid book counts as stale.
        book_stale_after_us: u64 = 2_000_000,
        /// Width of one price band of the zone map.
        band_width_bps: f64 = 5.0,
        /// Decisions the log keeps for the scoreboard.
        log_capacity: usize = 4_096,
    }
}

impl DirectionHostSettings {
    pub(crate) fn invalid_scale_key(&self) -> Option<&'static str> {
        None
    }
    pub(crate) fn invalid_extra_key(&self) -> Option<&'static str> {
        if !(100_000..=60_000_000).contains(&self.book_stale_after_us) {
            Some("direction.book_stale_after_us")
        } else if !(0.1..=1_000.0).contains(&self.band_width_bps) {
            Some("direction.band_width_bps")
        } else if !(16..=1_000_000).contains(&self.log_capacity) {
            Some("direction.log_capacity")
        } else {
            None
        }
    }
}
