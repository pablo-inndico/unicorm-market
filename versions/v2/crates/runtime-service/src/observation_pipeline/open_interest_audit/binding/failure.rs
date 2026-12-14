//! Internal provenance only: never capture authority, retry policy or wire state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub(crate) enum CaptureBindingFailureReason {
    Unobserved,
    BaseStatusMissing,
    // Historical diagnostic-lock provenance; never reused for control contention.
    #[allow(dead_code)]
    BaseStatusContended,
    BaseStatusPoisoned,
    BaseStatusIdentityInvalid,
    AuthorityContended,
    AuthorityPoisoned,
    AuthorityNoEpoch,
    AuthorityRevoked,
    AuthorityIdMismatch,
    BaseControlUnavailable,
    BaseControlContended,
    BaseControlPoisoned,
}

impl CaptureBindingFailureReason {
    #[cfg(test)]
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Unobserved => "UNOBSERVED",
            Self::BaseStatusMissing => "BASE_STATUS_MISSING",
            Self::BaseStatusContended => "BASE_STATUS_CONTENDED",
            Self::BaseStatusPoisoned => "BASE_STATUS_POISONED",
            Self::BaseStatusIdentityInvalid => "BASE_STATUS_IDENTITY_INVALID",
            Self::AuthorityContended => "AUTHORITY_CONTENDED",
            Self::AuthorityPoisoned => "AUTHORITY_POISONED",
            Self::AuthorityNoEpoch => "AUTHORITY_NO_EPOCH",
            Self::AuthorityRevoked => "AUTHORITY_REVOKED",
            Self::AuthorityIdMismatch => "AUTHORITY_ID_MISMATCH",
            Self::BaseControlUnavailable => "BASE_CONTROL_UNAVAILABLE",
            Self::BaseControlContended => "BASE_CONTROL_CONTENDED",
            Self::BaseControlPoisoned => "BASE_CONTROL_POISONED",
        }
    }
}
