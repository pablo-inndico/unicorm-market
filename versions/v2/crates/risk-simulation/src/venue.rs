//! Simulated venue for the protective stop, with fault injection.
//! Simulation only: the real Shadow adapter belongs to V2-8.
use v2_risk_contracts::{ProtectionEvent, TradeSide, TriggerPriceKind};
use v2_runtime_core::{BaseQuantity, DurationMicros, PriceQuotePerBase, UnixMicros};

/// How the simulated venue misbehaves when asked to place the stop.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Fault {
    None,
    Reject,
    Silence,
    LateAck { delay_us: DurationMicros },
}

/// One resting protective stop and at most one request in flight.
#[derive(Clone, Copy, Debug)]
pub struct ShadowVenue {
    fault: Fault,
    ack_latency_us: DurationMicros,
    ack_timeout_us: DurationMicros,
    pending: Option<(UnixMicros, PriceQuotePerBase, BaseQuantity)>,
    resting_trigger: Option<PriceQuotePerBase>,
}

impl ShadowVenue {
    pub fn new(fault: Fault) -> Self {
        Self {
            fault,
            ack_latency_us: 150_000,
            ack_timeout_us: 1_000_000,
            pending: None,
            resting_trigger: None,
        }
    }
    /// A venue that already holds the acknowledged stop (restart recovery).
    pub fn resting(trigger: PriceQuotePerBase) -> Self {
        Self {
            resting_trigger: Some(trigger),
            ..Self::new(Fault::None)
        }
    }
    /// Sends the protective stop request.
    pub fn place(
        &mut self,
        now_us: UnixMicros,
        trigger: PriceQuotePerBase,
        quantity: BaseQuantity,
    ) -> ProtectionEvent {
        self.pending = Some((now_us, trigger, quantity));
        ProtectionEvent::Requested { at_us: now_us }
    }
    /// Venue fact due at `now_us`, if any.
    pub fn poll(&mut self, now_us: UnixMicros) -> Option<ProtectionEvent> {
        let (requested_us, trigger, quantity) = self.pending?;
        let elapsed = now_us.saturating_sub(requested_us);
        let acknowledged = ProtectionEvent::Acknowledged {
            trigger_price: trigger,
            covered_quantity: quantity,
            trigger_kind: TriggerPriceKind::MarkPrice,
            at_us: now_us,
        };
        let event = match self.fault {
            Fault::None if elapsed >= self.ack_latency_us => acknowledged,
            Fault::LateAck { delay_us } if elapsed >= delay_us => acknowledged,
            Fault::Reject if elapsed >= self.ack_latency_us => ProtectionEvent::Rejected,
            Fault::Silence if elapsed >= self.ack_timeout_us => {
                ProtectionEvent::AcknowledgementTimedOut { at_us: now_us }
            }
            _ => return None,
        };
        self.pending = None;
        if matches!(event, ProtectionEvent::Acknowledged { .. }) {
            self.resting_trigger = Some(trigger);
        }
        Some(event)
    }
    /// A resting stop is a market order once triggered: it fills at the
    /// observed price, which can be worse than its trigger. It fires at the
    /// venue whether or not the local process can see the market.
    pub fn stop_fill(&self, side: TradeSide, mark: PriceQuotePerBase) -> Option<PriceQuotePerBase> {
        let trigger = self.resting_trigger?;
        let crossed = match side {
            TradeSide::Long => mark <= trigger,
            TradeSide::Short => mark >= trigger,
        };
        crossed.then_some(mark)
    }
}
