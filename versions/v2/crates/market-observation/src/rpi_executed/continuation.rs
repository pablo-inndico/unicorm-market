//! In-memory domain state only: no durable seed, source or parent-fence authority.
use super::{
    Contribution, RpiExecutedReducer, arithmetic::ArithmeticState, backing,
    exact_sum::ExactQuantity,
};
use crate::PairIdentity;
use std::time::{Duration, Instant};
use v2_runtime_core::{BaseQuantity, DurationMicros, SharedSettingsSnapshot, UnixMicros};
mod restore;
mod validation;
pub use restore::RpiRestoreBuilder;

/// Actual words and caches; streamed rows verify, never replace, captured sums.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RpiContinuationHeader {
    pub schema_version: u32,
    pub settings_revision: u64,
    pub settings_fingerprint: u64,
    pub pair: PairIdentity,
    pub window_us: DurationMicros,
    pub capacity: usize,
    pub retained_samples: usize,
    pub total_quantity: BaseQuantity,
    pub rpi_quantity: BaseQuantity,
    pub missing_non_rpi: usize,
    pub covered_non_rpi: usize,
    pub last_sequence: Option<u64>,
    pub last_receive_time_us: UnixMicros,
    pub capacity_loss_until_us: UnixMicros,
    pub overflow_until_us: UnixMicros,
    pub total_words: [u64; 34],
    pub rpi_words: [u64; 34],
    pub arithmetic_gaps: usize,
    pub arithmetic_invalid: bool,
}
impl RpiContinuationHeader {
    pub const SCHEMA_VERSION: u32 = 2;
    /// Validate scalar metadata against the complete Settings and causal cut.
    /// No ring allocation/read, timer refresh or contribution validation occurs.
    pub fn validate_for(
        &self,
        settings: &SharedSettingsSnapshot,
        cut: UnixMicros,
    ) -> Result<(), RpiContinuationError> {
        validation::header(self, settings, cut)
    }
}

/// One retained contribution, not a newly received provider trade.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RpiContinuationRow {
    pub receive_time_us: UnixMicros,
    pub total_quantity: BaseQuantity,
    pub rpi_quantity: Option<BaseQuantity>,
    pub missing_provider_quantity: bool,
}
impl From<Contribution> for RpiContinuationRow {
    fn from(v: Contribution) -> Self {
        Self {
            receive_time_us: v.receive_time_us,
            total_quantity: v.total_quantity,
            rpi_quantity: v.rpi_quantity,
            missing_provider_quantity: v.missing_provider_quantity,
        }
    }
}
impl From<RpiContinuationRow> for Contribution {
    fn from(v: RpiContinuationRow) -> Self {
        Self {
            receive_time_us: v.receive_time_us,
            total_quantity: v.total_quantity,
            rpi_quantity: v.rpi_quantity,
            missing_provider_quantity: v.missing_provider_quantity,
        }
    }
}

/// Closed rejection; never fabricates a partial successful checkpoint.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RpiContinuationError {
    Invalid(&'static str),
    Unsupported,
    Cancelled,
    Expired,
    Reset,
    Exhausted,
    OwnerGone,
    Overwritten,
    OutOfRange,
}
impl std::fmt::Display for RpiContinuationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RPI continuation: {self:?}")
    }
}
impl std::error::Error for RpiContinuationError {}
impl From<backing::ReadError> for RpiContinuationError {
    fn from(e: backing::ReadError) -> Self {
        match e {
            backing::ReadError::Unsupported => Self::Unsupported,
            backing::ReadError::Cancelled => Self::Cancelled,
            backing::ReadError::Expired => Self::Expired,
            backing::ReadError::Reset => Self::Reset,
            backing::ReadError::Exhausted => Self::Exhausted,
            backing::ReadError::OwnerGone => Self::OwnerGone,
            backing::ReadError::Overwritten => Self::Overwritten,
            backing::ReadError::OutOfRange => Self::OutOfRange,
        }
    }
}

/// Copied header, full Settings and weak-only fixed original-range capability.
#[derive(Clone, Debug)]
pub struct RpiContinuationCursor {
    header: RpiContinuationHeader,
    settings: SharedSettingsSnapshot,
    cursor: backing::Cursor,
}
impl RpiContinuationCursor {
    #[must_use]
    pub fn header(&self) -> &RpiContinuationHeader {
        &self.header
    }
    #[must_use]
    pub fn settings(&self) -> &SharedSettingsSnapshot {
        &self.settings
    }
    /// One bounded attempt; no retry, writer lock or strong page in the result.
    pub fn read(&self, offset: usize) -> Result<RpiContinuationRow, RpiContinuationError> {
        self.cursor
            .read(offset)
            .map(|words| Contribution::from_words(words).into())
            .map_err(Into::into)
    }
    /// Validate during sink waits/after completion, INCLUDING empty exports.
    /// Previously copied slots need not remain unmodified; no tag rescan occurs.
    pub fn validate(&self) -> Result<(), RpiContinuationError> {
        self.cursor.validate().map_err(Into::into)
    }
    pub fn cancel(&self) {
        self.cursor.cancel();
    }
}

impl RpiExecutedReducer {
    /// Captures actual state without advancing time or copying the whole window.
    /// Settings equality does not authenticate its original configuring allocation.
    pub fn begin_continuation(
        &self,
        settings: &SharedSettingsSnapshot,
        cut: UnixMicros,
    ) -> Result<RpiContinuationCursor, RpiContinuationError> {
        let started = Instant::now();
        let header = RpiContinuationHeader {
            schema_version: RpiContinuationHeader::SCHEMA_VERSION,
            settings_revision: settings.revision(),
            settings_fingerprint: settings.fingerprint(),
            pair: PairIdentity::new(settings.pair().as_str())
                .map_err(|_| RpiContinuationError::Invalid("pair"))?,
            window_us: self.window_us,
            capacity: self.capacity,
            retained_samples: self.values.len(),
            total_quantity: self.arithmetic.total_quantity,
            rpi_quantity: self.arithmetic.rpi_quantity,
            missing_non_rpi: self.missing_non_rpi,
            covered_non_rpi: self.covered_non_rpi,
            last_sequence: self.last_sequence,
            last_receive_time_us: self.last_receive_time_us,
            capacity_loss_until_us: self.capacity_loss_until_us,
            overflow_until_us: self.overflow_until_us,
            total_words: self.arithmetic.total.words,
            rpi_words: self.arithmetic.rpi.words,
            arithmetic_gaps: self.arithmetic.gaps,
            arithmetic_invalid: self.arithmetic.invalid,
        };
        validation::header(&header, settings, cut)?;
        let expires = started
            .checked_add(Duration::from_micros(2_000_000))
            .ok_or(RpiContinuationError::Expired)?;
        let cursor = self.values.capture(expires)?;
        Ok(RpiContinuationCursor {
            header,
            settings: settings.clone(),
            cursor,
        })
    }
}

#[cfg(test)]
#[path = "continuation_exact_spec.rs"]
mod exact_spec;
#[cfg(test)]
#[path = "continuation_profile_spec.rs"]
mod profile_spec;
#[cfg(test)]
#[path = "continuation_spec.rs"]
mod spec;
