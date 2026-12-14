//! Immutable adapter-frame identity; no market metric or internal configuration.
use crate::{
    AdapterConfig, AdapterPairIdentity, FuturesMarketFamily, FuturesStreamRoute, SourceProvenance,
};
use v2_runtime_core::{MarketEvent, UnixMicros};

/// The two canonical mark representations have different opaque sequence words.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MarkPriceFrameKind {
    MarkOnly,
    Reference,
}

/// Exact frame association. Floating-point payloads retain their original bits.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MarkPriceFrame {
    pub kind: MarkPriceFrameKind,
    pub provider_sequence: u64,
    pub event_time_us: UnixMicros,
    pub receive_time_us: UnixMicros,
    pub mark_price_bits: u64,
    pub index_price_bits: Option<u64>,
    pub estimated_settle_price_bits: Option<u64>,
    pub funding_rate_bits: Option<u64>,
    pub next_funding_time_us: Option<UnixMicros>,
}

/// Captured attempt context attached to the same parsed mark frame.
/// Configured identity is an external adapter DTO, not reduced runtime Settings.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MarkPriceCompanion {
    pub market_family: FuturesMarketFamily,
    pub route: FuturesStreamRoute,
    pub symbol: AdapterPairIdentity,
    pub pair: AdapterPairIdentity,
    pub source_generation: u64,
    pub source_revision: u64,
    pub source_fingerprint: u64,
    pub frame: MarkPriceFrame,
}

impl MarkPriceFrame {
    /// Copies exact normalized frame words without interpreting opaque sequences.
    #[must_use]
    pub fn from_event(event: &MarketEvent) -> Option<Self> {
        match event {
            MarketEvent::MarkPrice(v) => Some(Self {
                kind: MarkPriceFrameKind::MarkOnly,
                provider_sequence: v.exchange_time_us,
                event_time_us: v.exchange_time_us,
                receive_time_us: v.received_time_us,
                mark_price_bits: v.mark_price.to_bits(),
                index_price_bits: None,
                estimated_settle_price_bits: None,
                funding_rate_bits: None,
                next_funding_time_us: None,
            }),
            MarketEvent::ReferencePrice(v) => Some(Self {
                kind: MarkPriceFrameKind::Reference,
                provider_sequence: v.source.sequence,
                event_time_us: v.source.event_time_us,
                receive_time_us: v.source.receive_time_us,
                mark_price_bits: v.mark_price.to_bits(),
                index_price_bits: v.index_price.map(f64::to_bits),
                estimated_settle_price_bits: v.estimated_settle_price.map(f64::to_bits),
                funding_rate_bits: v.funding_rate.map(f64::to_bits),
                next_funding_time_us: v.next_funding_time_us,
            }),
            _ => None,
        }
    }
}

impl MarkPriceCompanion {
    /// Uses the attempt and coherent provenance already captured by the parser.
    pub(super) fn capture(
        event: &MarketEvent,
        config: &AdapterConfig,
        generation: u64,
        provenance: SourceProvenance,
    ) -> Option<Self> {
        Some(Self {
            frame: MarkPriceFrame::from_event(event)?,
            market_family: config.market_family,
            route: config.route,
            symbol: AdapterPairIdentity::new(&config.symbol).ok()?,
            pair: AdapterPairIdentity::new(&config.pair).ok()?,
            source_generation: generation,
            source_revision: provenance.source_revision,
            source_fingerprint: provenance.source_fingerprint,
        })
    }
}

#[cfg(test)]
#[path = "mark_spec.rs"]
mod spec;
