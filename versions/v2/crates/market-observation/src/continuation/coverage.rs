use super::ContinuationError;

/// Whether omission counts are exact or known conservative lower bounds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CoveragePrecision {
    Exact,
    LowerBound,
}
impl CoveragePrecision {
    /// Closed precision code; existing storage formats remain unchanged.
    #[must_use]
    pub const fn code(self) -> u16 {
        match self {
            Self::Exact => 1,
            Self::LowerBound => 2,
        }
    }
    /// Rejects unknown precision rather than assuming exact accounting.
    pub const fn from_code(code: u16) -> Result<Self, ContinuationError> {
        match code {
            1 => Ok(Self::Exact),
            2 => Ok(Self::LowerBound),
            _ => Err(ContinuationError::UnknownCode),
        }
    }
}

/// Permanent recording omissions, separate from a recoverable state boundary.
/// Rows and transitions are distinct counts; neither represents price evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HistoryCoverage {
    omitted_rows: u64,
    omitted_transitions: u64,
    precision: CoveragePrecision,
}
impl Default for HistoryCoverage {
    fn default() -> Self {
        Self::new()
    }
}
impl HistoryCoverage {
    /// Initial exact-zero ledger, not proof that all inputs were recorded.
    #[must_use]
    pub const fn new() -> Self {
        Self::from_counts(0, 0, CoveragePrecision::Exact)
    }
    /// Value construction does not prove that a persisted summary is authentic.
    #[must_use]
    pub const fn from_counts(
        omitted_rows: u64,
        omitted_transitions: u64,
        precision: CoveragePrecision,
    ) -> Self {
        Self {
            omitted_rows,
            omitted_transitions,
            precision,
        }
    }
    /// Recorded count of omitted ordinary/provider rows.
    #[must_use]
    pub const fn omitted_rows(self) -> u64 {
        self.omitted_rows
    }
    /// Recorded count of omitted completed state transitions.
    #[must_use]
    pub const fn omitted_transitions(self) -> u64 {
        self.omitted_transitions
    }
    /// Exactness of these counts, independent of future recoverability.
    #[must_use]
    pub const fn precision(self) -> CoveragePrecision {
        self.precision
    }
    /// True only for exact-zero omission counts. This does NOT independently
    /// establish provider-feed completeness or artifact/lineage validity.
    #[must_use]
    pub const fn is_complete(self) -> bool {
        self.omitted_rows == 0
            && self.omitted_transitions == 0
            && matches!(self.precision, CoveragePrecision::Exact)
    }
    /// Attribute newly identified omissions once; do not add a repeated
    /// cumulative snapshot or a new seed as if it were fresh loss evidence.
    pub fn record_omission(&mut self, rows: u64, transitions: u64) {
        let next_rows = self.omitted_rows.checked_add(rows);
        let next_transitions = self.omitted_transitions.checked_add(transitions);
        if next_rows.is_none() || next_transitions.is_none() {
            self.mark_non_exact();
        }
        self.omitted_rows = next_rows.unwrap_or(u64::MAX);
        self.omitted_transitions = next_transitions.unwrap_or(u64::MAX);
    }
    /// Preserve uncertainty without inventing an unavailable numeric count.
    pub fn mark_non_exact(&mut self) {
        self.precision = CoveragePrecision::LowerBound;
    }
    /// Possibly overlapping nonempty summaries cannot be summed as exact.
    /// Componentwise maxima are lower bounds. Exact-zero evidence is neutral;
    /// an already non-exact summary never regains Exact precision.
    pub fn merge_lower_bound(&mut self, other: Self) {
        if other.is_complete() {
            return;
        }
        if self.is_complete() {
            *self = other;
            return;
        }
        self.omitted_rows = self.omitted_rows.max(other.omitted_rows);
        self.omitted_transitions = self.omitted_transitions.max(other.omitted_transitions);
        self.mark_non_exact();
    }
}
