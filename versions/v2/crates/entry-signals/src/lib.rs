//! V2-6 short-horizon entry signals and empirical first-passage frequencies.
//!
//! Pure domain code: no I/O, no clock, no venue, no storage. Every signal
//! states its definition, formula, source, hypothesis and validation in its
//! module. Thresholds are hypothesis parameters, not a calibrated policy: a
//! signal only proposes a direction; the economic decision belongs to the
//! net-utility rule of Risk, fed by the first-passage frequencies measured
//! on earlier candidates of the same signal.
mod agreement;
mod bars;
mod channel;
mod channel_line;
mod context;
mod depletion;
mod evidence;
mod evidence_piece;
mod first_passage;
mod fusion;
mod move_state;
mod ofi;
pub mod pieces;
mod reliability;
mod remaining_passage;
mod response;
mod scale;
mod scoreboard;
mod sweep;
pub mod units;
mod volatility;
mod zones;

pub use agreement::Agreement;
pub use bars::{MinuteBar, MinuteBars};
pub use channel::{
    Channel, ChannelInput, ChannelReading, ChannelState, Edges, Hot, NoChannel, channel,
};
pub use context::{ContextBucket, MarketContext, RangePosition, Trend, range_position, trend};
pub use depletion::{DepletionReading, QueueDepletion};
pub use evidence::{
    Abstention, Evidence, EvidenceDescriptor, EvidenceError, EvidenceFamily, Freshness,
    HorizonRole, Strength,
};
pub use evidence_piece::{DecisionInstant, EvidencePiece, PieceContractError, evaluate};
pub use first_passage::{FirstPassageEstimate, FirstPassageSample, PathOutcome, VirtualPath};
pub use fusion::{Fused, FusedOutcome, NoTrade, context_rung, fuse};
pub use move_state::{MoveLabel, MoveReading, MoveState, move_state};
pub use ofi::{OfiReading, OfiSignal, OfiWindow, ofi_increment};
pub use reliability::Reliability;
pub use remaining_passage::{
    GridCell, GridOutlook, Passage, PassageGrid, PathVisits, driftless_passage,
};
pub use response::{ResponseCurve, ResponseProbe};
pub use scale::RollingScale;
pub use scoreboard::{HorizonScore, PricePoint, RecordedDecision, Scorecard, control_side, score};
pub use sweep::{SweepDetector, SweepReading};
pub use volatility::forecast_sigma_bps;
pub use zones::{PriceBand, Zone, ZoneError, ZoneMap, ZoneStats, zone_map};

/// Direction a signal proposes for the midpoint.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Direction {
    Up,
    Down,
}

impl Direction {
    /// `+1` for `Up`, `-1` for `Down`.
    pub fn sign(self) -> f64 {
        match self {
            Self::Up => 1.0,
            Self::Down => -1.0,
        }
    }
}

/// Best bid and ask of one published book state. Prices in quote per base,
/// quantities in base units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BestQuote {
    pub bid_price: f64,
    pub bid_quantity: f64,
    pub ask_price: f64,
    pub ask_quantity: f64,
}

#[path = "context_spec.rs"]
mod context_spec;
#[path = "depletion_spec.rs"]
mod depletion_spec;
#[path = "evidence_piece_spec.rs"]
mod evidence_piece_spec;
#[path = "evidence_spec.rs"]
mod evidence_spec;
#[path = "first_passage_spec.rs"]
mod first_passage_spec;
#[path = "ofi_spec.rs"]
mod ofi_spec;
#[path = "remaining_passage_spec.rs"]
mod remaining_passage_spec;
#[path = "response_spec.rs"]
mod response_spec;
#[path = "sweep_spec.rs"]
mod sweep_spec;
#[path = "volatility_spec.rs"]
mod volatility_spec;
