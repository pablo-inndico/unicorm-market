#![cfg(test)]
use crate::{is_confirmed_for, transition};
use v2_risk_contracts::{ProtectionEvent as E, ProtectionState as S, TriggerPriceKind};

const KIND: TriggerPriceKind = TriggerPriceKind::MarkPrice;
fn confirmed() -> S {
    S::Confirmed {
        trigger_price: 99_840.0,
        covered_quantity: 0.030,
        trigger_kind: KIND,
        acknowledged_at_us: 20,
    }
}
fn ack() -> E {
    E::Acknowledged {
        trigger_price: 99_840.0,
        covered_quantity: 0.030,
        trigger_kind: KIND,
        at_us: 20,
    }
}
fn verified() -> E {
    E::Verified {
        trigger_price: 99_840.0,
        covered_quantity: 0.030,
        trigger_kind: KIND,
        at_us: 20,
    }
}

#[test]
fn not_placed_becomes_pending_when_requested() {
    assert_eq!(
        transition(S::NotPlaced, E::Requested { at_us: 10 }),
        Ok(S::Pending {
            requested_at_us: 10
        })
    );
}
#[test]
fn pending_becomes_confirmed_on_acknowledgement() {
    assert_eq!(
        transition(
            S::Pending {
                requested_at_us: 10
            },
            ack()
        ),
        Ok(confirmed())
    );
}
#[test]
fn pending_becomes_rejected_on_rejection() {
    assert_eq!(
        transition(
            S::Pending {
                requested_at_us: 10
            },
            E::Rejected
        ),
        Ok(S::Rejected)
    );
}
#[test]
fn pending_becomes_unknown_since_the_request_when_acknowledgement_times_out() {
    assert_eq!(
        transition(
            S::Pending {
                requested_at_us: 10
            },
            E::AcknowledgementTimedOut { at_us: 90 }
        ),
        Ok(S::Unknown { since_us: 10 })
    );
}
#[test]
fn confirmed_becomes_pending_on_replacement() {
    assert_eq!(
        transition(confirmed(), E::ReplacementRequested { at_us: 30 }),
        Ok(S::Pending {
            requested_at_us: 30
        })
    );
}
#[test]
fn confirmed_becomes_triggered_when_the_stop_fires() {
    assert_eq!(transition(confirmed(), E::Triggered), Ok(S::Triggered));
}
#[test]
fn confirmed_becomes_unknown_when_verification_is_lost() {
    assert_eq!(
        transition(confirmed(), E::VerificationLost { at_us: 40 }),
        Ok(S::Unknown { since_us: 40 })
    );
}
#[test]
fn unknown_becomes_confirmed_when_verified() {
    assert_eq!(
        transition(S::Unknown { since_us: 40 }, verified()),
        Ok(confirmed())
    );
}
#[test]
fn every_other_transition_is_illegal_and_reports_its_origin() {
    let pending = S::Pending {
        requested_at_us: 10,
    };
    let unknown = S::Unknown { since_us: 40 };
    let illegal = [
        (S::NotPlaced, ack()),
        (S::NotPlaced, E::Triggered),
        (S::NotPlaced, E::Rejected),
        (pending, E::Requested { at_us: 11 }),
        (pending, E::Triggered),
        (pending, verified()),
        (confirmed(), ack()),
        (confirmed(), E::Rejected),
        (confirmed(), E::Requested { at_us: 11 }),
        (unknown, ack()),
        (unknown, E::Triggered),
        (S::Rejected, ack()),
        (S::Rejected, E::Requested { at_us: 11 }),
        (S::Triggered, ack()),
        (S::Triggered, E::ReplacementRequested { at_us: 50 }),
        (S::Triggered, verified()),
    ];
    for (from, event) in illegal {
        let error = transition(from, event).unwrap_err();
        assert_eq!((error.from, error.event), (from, event));
    }
}
#[test]
fn protected_quantity_mismatch_is_not_confirmed() {
    assert!(is_confirmed_for(&confirmed(), 0.030));
    assert!(
        !is_confirmed_for(&confirmed(), 0.020),
        "after a partial the old stop over-covers"
    );
    assert!(!is_confirmed_for(&confirmed(), 0.040));
    for state in [
        S::NotPlaced,
        S::Pending { requested_at_us: 1 },
        S::Rejected,
        S::Unknown { since_us: 1 },
        S::Triggered,
    ] {
        assert!(!is_confirmed_for(&state, 0.030));
    }
}
