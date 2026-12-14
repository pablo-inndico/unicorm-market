//! The plain form of a measurement record, for anything that keeps it:
//! owned values only, every label as text, so it can be written and read
//! back without the engine that produced it. MEASUREMENT ONLY.
//!
//! It is a projection: each piece keeps its name, role, family, signed
//! strength at the decision instant and the reason it abstained; the
//! expiry of the evidence is not kept.
use v2_entry_signals::units::{
    BasisPoints, Fraction, PriceQuotePerBase, QuoteAmount, Ratio, UnixMicros,
};
use v2_entry_signals::{Direction, RecordedDecision, Zone};

use crate::{Call, LiveRow, Measurement};

/// One piece of a record.
#[derive(Clone, Debug, PartialEq)]
pub struct PieceRow {
    pub piece: String,
    pub role: String,
    pub family: String,
    /// Positive up, negative down, zero when the piece gave no vote.
    pub signed_strength: Ratio,
    /// Why the piece gave no vote; empty when it voted.
    pub abstention: String,
}

/// A ceiling or a floor of the zone map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoneRow {
    pub distance_bps: BasisPoints,
    pub strength: Fraction,
    /// Visits of the day that held the zone and that broke it.
    pub held: u32,
    pub broken: u32,
    /// Aggressor notional absorbed on the visits that held, in quote.
    pub absorbed_quote: QuoteAmount,
    /// Resting depth over the mean of the reachable bands.
    pub depth_ratio: Ratio,
    /// Mean share of the hits the zone replaced on its tested visits.
    pub refill_share: Option<Fraction>,
}

/// The pressure on the band the price is visiting
/// (`direction-host::pressure`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PressureRow {
    pub low_price: PriceQuotePerBase,
    pub high_price: PriceQuotePerBase,
    /// +1 when buyers push up into the band, -1 when sellers push down.
    pub from: i64,
    pub elapsed_us: u64,
    pub pushed_quote: QuoteAmount,
    /// Quote per second since the visit started.
    pub push_rate: f64,
    /// Displayed depth of the side being hit, in quote.
    pub depth_quote: Option<QuoteAmount>,
    /// Share of the taken notional put back; see `pressure`.
    pub refill_ratio: Option<Ratio>,
}

/// One measurement record in plain form.
#[derive(Clone, Debug, PartialEq)]
pub struct LogRecord {
    /// Exchange time of the decision.
    pub instant_us: UnixMicros,
    pub settings_fingerprint: u64,
    pub reference_price: Option<PriceQuotePerBase>,
    /// `None` is NO_TRADE.
    pub side: Option<Direction>,
    pub strength: Option<Fraction>,
    /// Why no side was named; empty when one was.
    pub reason: String,
    pub ceiling: Option<ZoneRow>,
    pub floor: Option<ZoneRow>,
    /// The agreement, the state of the move and the raw readings.
    pub live: LiveRow,
    pub pieces: Vec<PieceRow>,
    /// Pieces that could not be evaluated.
    pub skipped: Vec<String>,
    /// The pressure on the band the price was visiting.
    pub pressure: Option<PressureRow>,
}

fn zone(zone: Zone) -> ZoneRow {
    ZoneRow {
        distance_bps: zone.distance_bps(),
        strength: zone.strength(),
        held: zone.stats().held,
        broken: zone.stats().broken,
        absorbed_quote: zone.stats().absorbed_quote,
        depth_ratio: zone.stats().depth_ratio,
        refill_share: zone.stats().refill_share,
    }
}

impl LogRecord {
    /// The record as one line of the decision log the scoreboard reads;
    /// `None` when it has no reference price to score against.
    #[must_use]
    pub fn decision(&self) -> Option<RecordedDecision> {
        Some(RecordedDecision {
            at_us: self.instant_us,
            reference_price: self.reference_price?,
            side: self.side,
        })
    }
}

impl Measurement {
    /// The nearest ceiling and floor in plain form.
    #[must_use]
    pub fn zone_rows(&self) -> (Option<ZoneRow>, Option<ZoneRow>) {
        let zones = self.zones;
        (
            zones.and_then(|zones| zones.ceiling()).map(zone),
            zones.and_then(|zones| zones.floor()).map(zone),
        )
    }

    /// The plain form of this record.
    #[must_use]
    pub fn log(&self) -> LogRecord {
        let (side, strength, reason) = match self.call {
            Call::Side {
                direction,
                strength,
            } => (Some(direction), Some(strength), String::new()),
            Call::NoTrade(reason) => (None, None, format!("{reason:?}")),
        };
        let piece = |read: &v2_entry_signals::Evidence| PieceRow {
            piece: read.piece().to_owned(),
            role: format!("{:?}", read.role()),
            family: format!("{:?}", read.family()),
            signed_strength: read.signed_strength_at(self.instant_us),
            abstention: read
                .abstention()
                .map_or_else(String::new, |why| format!("{why:?}")),
        };
        LogRecord {
            instant_us: self.instant_us,
            settings_fingerprint: self.settings_fingerprint,
            reference_price: self.reference_price,
            side,
            strength,
            reason,
            ceiling: self.zone_rows().0,
            floor: self.zone_rows().1,
            live: LiveRow::of(self),
            pieces: self.evidence.iter().map(piece).collect(),
            skipped: self.skipped.iter().map(|name| (*name).to_owned()).collect(),
            pressure: self.pressure,
        }
    }
}
