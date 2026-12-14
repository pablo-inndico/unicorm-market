//! State of the venue-resident protective stop of an open position.
use v2_runtime_core::{BaseQuantity, PriceQuotePerBase, UnixMicros};

/// Price stream that triggers the protective stop.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TriggerPriceKind {
    MarkPrice,
    LastPrice,
}

/// Lifecycle of the protective stop. Only `Confirmed` bounds the loss.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProtectionState {
    NotPlaced,
    Pending {
        requested_at_us: UnixMicros,
    },
    Confirmed {
        trigger_price: PriceQuotePerBase,
        covered_quantity: BaseQuantity,
        trigger_kind: TriggerPriceKind,
        acknowledged_at_us: UnixMicros,
    },
    Rejected,
    /// No acknowledgement in time, or unverifiable after a reconnect.
    Unknown {
        since_us: UnixMicros,
    },
    Triggered,
}

/// Facts reported by the venue adapter (the Shadow simulator in V2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProtectionEvent {
    Requested {
        at_us: UnixMicros,
    },
    Acknowledged {
        trigger_price: PriceQuotePerBase,
        covered_quantity: BaseQuantity,
        trigger_kind: TriggerPriceKind,
        at_us: UnixMicros,
    },
    Rejected,
    AcknowledgementTimedOut {
        at_us: UnixMicros,
    },
    ReplacementRequested {
        at_us: UnixMicros,
    },
    Triggered,
    VerificationLost {
        at_us: UnixMicros,
    },
    Verified {
        trigger_price: PriceQuotePerBase,
        covered_quantity: BaseQuantity,
        trigger_kind: TriggerPriceKind,
        at_us: UnixMicros,
    },
}
