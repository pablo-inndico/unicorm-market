//! Deterministic fault injection for live shadow runs.
use v2_risk_simulation::Fault;
use v2_runtime_core::DurationMicros;

const LOSS_FROM_US: u64 = 20_000_000;
const LOSS_UNTIL_US: u64 = 80_000_000;

/// A failure injected into one shadow trade. The market data stays real.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InjectedFault {
    None,
    /// The venue rejects the protective stop.
    RejectStop,
    /// The venue never answers the protective stop request.
    SilentVenue,
    /// The local process loses the market for 60 s with the position open;
    /// the venue still sees the real price.
    ConnectionLoss,
}

impl InjectedFault {
    /// Fixed cycle over the trades of a run: three of every six trades
    /// carry one fault each, so half the sample stays clean.
    pub fn for_trade(index: u64, enabled: bool) -> Self {
        match (enabled, index % 6) {
            (true, 2) => Self::RejectStop,
            (true, 4) => Self::SilentVenue,
            (true, 5) => Self::ConnectionLoss,
            _ => Self::None,
        }
    }
    /// What the simulated venue does with the stop request.
    pub fn venue(self) -> Fault {
        match self {
            Self::RejectStop => Fault::Reject,
            Self::SilentVenue => Fault::Silence,
            Self::None | Self::ConnectionLoss => Fault::None,
        }
    }
    /// Whether the local process is cut off at this offset from the open.
    pub fn hides_market(self, offset_us: DurationMicros) -> bool {
        self == Self::ConnectionLoss && (LOSS_FROM_US..LOSS_UNTIL_US).contains(&offset_us)
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::RejectStop => "RejectStop",
            Self::SilentVenue => "SilentVenue",
            Self::ConnectionLoss => "ConnectionLoss",
        }
    }
    /// Inverse of `name`; an unknown text is no fault.
    pub fn parse(text: &str) -> Self {
        [Self::RejectStop, Self::SilentVenue, Self::ConnectionLoss]
            .into_iter()
            .find(|fault| fault.name() == text)
            .unwrap_or(Self::None)
    }
}
