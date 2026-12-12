//! The shape every directional piece implements.
use crate::{Evidence, EvidenceDescriptor};

/// Why an answer broke the piece contract.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PieceContractError {
    ForeignDescriptor,
    ObservedAfterInstant,
    ForeignSettings,
}

/// The one instant a decision is taken at: exchange event time in
/// microseconds, and the fingerprint of the settings in force.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DecisionInstant {
    exchange_time_us: u64,
    settings_fingerprint: u64,
}

impl DecisionInstant {
    #[must_use]
    pub const fn new(exchange_time_us: u64, settings_fingerprint: u64) -> Self {
        Self {
            exchange_time_us,
            settings_fingerprint,
        }
    }
    #[must_use]
    pub const fn exchange_time_us(&self) -> u64 {
        self.exchange_time_us
    }
    #[must_use]
    pub const fn settings_fingerprint(&self) -> u64 {
        self.settings_fingerprint
    }
}

/// A directional piece.
///
/// A piece updates its own state as events arrive, through its own methods.
/// Reading it is separate and pure: `evidence_at` takes `&self`, so the same
/// state read at the same instant always yields equal evidence.
pub trait EvidencePiece {
    /// Fixed identity of the piece.
    fn descriptor(&self) -> EvidenceDescriptor;

    /// What the piece concludes from its current state at `instant`.
    fn evidence_at(&self, instant: DecisionInstant) -> Evidence;
}

/// Reads `piece` at `instant` and checks the answer against the contract:
/// its own descriptor, nothing observed after the instant, and the settings
/// of the decision.
pub fn evaluate<P: EvidencePiece + ?Sized>(
    piece: &P,
    instant: DecisionInstant,
) -> Result<Evidence, PieceContractError> {
    let evidence = piece.evidence_at(instant);
    if evidence.descriptor() != piece.descriptor() {
        return Err(PieceContractError::ForeignDescriptor);
    }
    if evidence.observed_at_us() > instant.exchange_time_us() {
        return Err(PieceContractError::ObservedAfterInstant);
    }
    if evidence.settings_fingerprint() != instant.settings_fingerprint() {
        return Err(PieceContractError::ForeignSettings);
    }
    Ok(evidence)
}
