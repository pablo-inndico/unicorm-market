//! Gap-free replacement of the protective stop (doc 04, section 3.1).
//!
//! The new order is confirmed before the previous one is cancelled, so the
//! position never has an instant without a confirmed resting stop.
use crate::{IllegalTransition, transition};
use v2_risk_contracts::{ProtectionEvent, ProtectionState};

/// Instruction for the venue adapter after a protection fact.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProtectionCommand {
    /// Nothing to send.
    None,
    /// The replacement is confirmed: cancel the order it supersedes.
    CancelSuperseded,
    /// The resting stop fired or the replacement failed: cancel the replacement.
    CancelReplacement,
}

/// Resting stop plus at most one in-flight replacement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProtectionBook {
    resting: ProtectionState,
    replacement: Option<ProtectionState>,
}

impl ProtectionBook {
    pub fn new() -> Self {
        Self {
            resting: ProtectionState::NotPlaced,
            replacement: None,
        }
    }
    /// State of the order that bounds the loss right now. Tier 0 reads this.
    pub fn effective(&self) -> ProtectionState {
        self.resting
    }
    pub fn replacement(&self) -> Option<ProtectionState> {
        self.replacement
    }
    /// Applies one venue fact. An illegal fact leaves the book unchanged.
    pub fn apply(
        &mut self,
        event: ProtectionEvent,
    ) -> Result<ProtectionCommand, IllegalTransition> {
        use ProtectionEvent as E;
        use ProtectionState as S;
        let illegal = IllegalTransition {
            from: self.resting,
            event,
        };
        match (self.replacement, event) {
            (None, E::ReplacementRequested { at_us }) => {
                if !matches!(self.resting, S::Confirmed { .. }) {
                    return Err(illegal);
                }
                // The resting stop stays confirmed while its successor is in flight.
                self.replacement = Some(S::Pending {
                    requested_at_us: at_us,
                });
                Ok(ProtectionCommand::None)
            }
            (Some(_), E::ReplacementRequested { .. }) => Err(illegal),
            (
                Some(pending),
                E::Acknowledged { .. } | E::Rejected | E::AcknowledgementTimedOut { .. },
            ) => {
                let outcome = transition(pending, event)?;
                self.replacement = None;
                Ok(match outcome {
                    S::Confirmed { .. } => {
                        self.resting = outcome;
                        ProtectionCommand::CancelSuperseded
                    }
                    S::Unknown { .. } => ProtectionCommand::CancelReplacement,
                    _ => ProtectionCommand::None,
                })
            }
            (replacement, _) => {
                self.resting = transition(self.resting, event)?;
                if self.resting == S::Triggered && replacement.is_some() {
                    self.replacement = None;
                    return Ok(ProtectionCommand::CancelReplacement);
                }
                Ok(ProtectionCommand::None)
            }
        }
    }
}

impl Default for ProtectionBook {
    fn default() -> Self {
        Self::new()
    }
}
