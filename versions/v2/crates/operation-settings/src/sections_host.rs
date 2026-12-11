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
    }
}

impl DirectionHostSettings {
    pub(crate) fn invalid_scale_key(&self) -> Option<&'static str> {
        None
    }
    pub(crate) fn invalid_extra_key(&self) -> Option<&'static str> {
        None
    }
}
