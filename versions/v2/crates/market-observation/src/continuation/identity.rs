use super::{ContinuationError, ProcessingFence};

/// Role projection sharing the observation parent's completed-turn fence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContinuationOwnerRole {
    OpenInterest,
    Reference,
    ExecutedRpi,
}

impl ContinuationOwnerRole {
    /// Stable role iteration order; the roles still have separate reducers.
    pub const ALL: [Self; 3] = [Self::OpenInterest, Self::Reference, Self::ExecutedRpi];
    /// Closed vocabulary code; not permission to write an existing wire schema.
    #[must_use]
    pub const fn code(self) -> u16 {
        match self {
            Self::OpenInterest => 1,
            Self::Reference => 2,
            Self::ExecutedRpi => 3,
        }
    }
    /// Rejects unsupported role codes rather than guessing a default role.
    pub const fn from_code(code: u16) -> Result<Self, ContinuationError> {
        match code {
            1 => Ok(Self::OpenInterest),
            2 => Ok(Self::Reference),
            3 => Ok(Self::ExecutedRpi),
            _ => Err(ContinuationError::UnknownCode),
        }
    }
}

/// Caller-assigned identity. Nonzero components do NOT prove global uniqueness.
/// Do not run concurrent clocks under the same instance; storage must also
/// claim/check its namespace before accepting any committed artifact.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ContinuationInstanceId {
    process_nonce: u64,
    owner_epoch: u64,
}

impl ContinuationInstanceId {
    /// Validates components only; this does not allocate or generate an ID.
    pub const fn new(process_nonce: u64, owner_epoch: u64) -> Result<Self, ContinuationError> {
        if process_nonce == 0 || owner_epoch == 0 {
            return Err(ContinuationError::ZeroInstanceComponent);
        }
        Ok(Self {
            process_nonce,
            owner_epoch,
        })
    }
    /// Caller-supplied process component, not a generated uniqueness proof.
    #[must_use]
    pub const fn process_nonce(self) -> u64 {
        self.process_nonce
    }
    /// Caller-supplied observation owner instance within the process component.
    #[must_use]
    pub const fn owner_epoch(self) -> u64 {
        self.owner_epoch
    }
}

/// Declared state origin; validation below checks metadata, not private state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BoundaryOrigin {
    GenuineEmpty,
    Inherited,
}

impl BoundaryOrigin {
    /// Closed origin code; neither code certifies underlying private state.
    #[must_use]
    pub const fn code(self) -> u16 {
        match self {
            Self::GenuineEmpty => 1,
            Self::Inherited => 2,
        }
    }
    /// Refuses unknown origin codes.
    pub const fn from_code(code: u16) -> Result<Self, ContinuationError> {
        match code {
            1 => Ok(Self::GenuineEmpty),
            2 => Ok(Self::Inherited),
            _ => Err(ContinuationError::UnknownCode),
        }
    }
    /// F>0 cannot be declared genuine initial state. F0 is necessary, NOT
    /// sufficient: the complete domain state still needs independent validation.
    pub const fn validate_at(self, fence: ProcessingFence) -> Result<(), ContinuationError> {
        if matches!(self, Self::GenuineEmpty) && fence.ordinal() != 0 {
            Err(ContinuationError::InvalidEmptyOrigin)
        } else {
            Ok(())
        }
    }
}
