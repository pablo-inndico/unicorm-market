//! Transitions of the venue-resident protective stop (doc 04, section 3.1).
use v2_risk_contracts::{ProtectionEvent, ProtectionState};
use v2_runtime_core::BaseQuantity;

/// An event the current state cannot accept. The state is left unchanged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IllegalTransition {
    pub from: ProtectionState,
    pub event: ProtectionEvent,
}

/// Applies one venue fact to the protection state.
pub fn transition(
    state: ProtectionState,
    event: ProtectionEvent,
) -> Result<ProtectionState, IllegalTransition> {
    use ProtectionEvent as E;
    use ProtectionState as S;
    Ok(match (state, event) {
        (S::NotPlaced, E::Requested { at_us }) => S::Pending {
            requested_at_us: at_us,
        },
        (
            S::Pending { .. },
            E::Acknowledged {
                trigger_price,
                covered_quantity,
                trigger_kind,
                at_us,
            },
        )
        | (
            S::Unknown { .. },
            E::Verified {
                trigger_price,
                covered_quantity,
                trigger_kind,
                at_us,
            },
        ) => S::Confirmed {
            trigger_price,
            covered_quantity,
            trigger_kind,
            acknowledged_at_us: at_us,
        },
        (S::Pending { .. }, E::Rejected) => S::Rejected,
        // A venue timeout does not restart the unprotected clock: the position
        // has been without a confirmed stop since the request.
        (S::Pending { requested_at_us }, E::AcknowledgementTimedOut { .. }) => S::Unknown {
            since_us: requested_at_us,
        },
        (S::Confirmed { .. }, E::VerificationLost { at_us }) => S::Unknown { since_us: at_us },
        (S::Confirmed { .. }, E::ReplacementRequested { at_us }) => S::Pending {
            requested_at_us: at_us,
        },
        (S::Confirmed { .. }, E::Triggered) => S::Triggered,
        (from, event) => return Err(IllegalTransition { from, event }),
    })
}

const QUANTITY_EPSILON: f64 = 1e-12;

/// True only when a confirmed stop covers exactly the open quantity.
pub fn is_confirmed_for(state: &ProtectionState, open_quantity: BaseQuantity) -> bool {
    matches!(state, ProtectionState::Confirmed { covered_quantity, .. }
        if (covered_quantity - open_quantity).abs() <= QUANTITY_EPSILON)
}
