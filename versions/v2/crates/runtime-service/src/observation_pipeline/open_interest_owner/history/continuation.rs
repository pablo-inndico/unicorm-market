//! Actual bounded deduplication state, not persisted-row counts or capture authority.
use super::{HistoricalTuple, HistoricalTupleLedger, RETAINED_TUPLES};
use crate::observation_pipeline::shell_state::{ShellStateError, ensure, scope};
use v2_market_dataset::BaseCaptureRunId;
use v2_market_observation::{HistoricalOpenInterestPeriod, PairIdentity};
use v2_runtime_core::SharedSettingsSnapshot;

/// Raw provider tuple bits retain duplicate/changed-key semantics, including signed zero.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::observation_pipeline) struct HistoricalLedgerRow {
    pub pair: PairIdentity,
    pub period: HistoricalOpenInterestPeriod,
    pub period_end_us: u64,
    pub open_interest_bits: u64,
    pub provider_value_bits: u64,
}
impl From<HistoricalTuple> for HistoricalLedgerRow {
    fn from(v: HistoricalTuple) -> Self {
        Self {
            pair: v.pair,
            period: v.period,
            period_end_us: v.period_end_us,
            open_interest_bits: v.open_interest_bits,
            provider_value_bits: v.provider_value_bits,
        }
    }
}
impl From<HistoricalLedgerRow> for HistoricalTuple {
    fn from(v: HistoricalLedgerRow) -> Self {
        Self {
            pair: v.pair,
            period: v.period,
            period_end_us: v.period_end_us,
            open_interest_bits: v.open_interest_bits,
            provider_value_bits: v.provider_value_bits,
        }
    }
}

/// Fixed logical oldest-to-newest prefix plus original optional capture binding.
/// Full Settings contents are retained; they do not authenticate discarded history.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::observation_pipeline) struct HistoricalLedgerState {
    pub schema_version: u32,
    pub settings: SharedSettingsSnapshot,
    pub capture: Option<BaseCaptureRunId>,
    pub retained_len: usize,
    pub retained: [Option<HistoricalLedgerRow>; RETAINED_TUPLES],
    pub greatest_period_end_us: u64,
}
impl HistoricalLedgerState {
    pub const SCHEMA_VERSION: u32 = 1;
    pub(in crate::observation_pipeline) fn validate(
        &self,
        s: &SharedSettingsSnapshot,
        cut: u64,
    ) -> Result<(), ShellStateError> {
        ensure(
            self.schema_version == Self::SCHEMA_VERSION,
            "oi.ledger.schema",
        )?;
        scope(&self.settings, s)?;
        ensure(self.retained_len <= RETAINED_TUPLES, "oi.ledger.count")?;
        ensure(
            self.capture.is_some() || self.retained_len == 0,
            "oi.ledger.capture",
        )?;
        let mut previous = None;
        for (i, slot) in self.retained.iter().enumerate() {
            ensure(
                slot.is_some() == (i < self.retained_len),
                "oi.ledger.layout",
            )?;
            let Some(row) = slot else {
                continue;
            };
            ensure(
                row.pair.as_str() == s.pair().as_str()
                    && row.period_end_us <= cut
                    && previous.is_none_or(|p| p < row.period_end_us),
                "oi.ledger.scope_order",
            )?;
            ensure(
                [row.open_interest_bits, row.provider_value_bits]
                    .into_iter()
                    .all(|bits| {
                        let value = f64::from_bits(bits);
                        value.is_finite() && value >= 0.0
                    }),
                "oi.ledger.value_bits",
            )?;
            previous = Some(row.period_end_us);
        }
        ensure(
            self.greatest_period_end_us == previous.unwrap_or(0),
            "oi.ledger.greatest",
        )
    }
}
impl TryFrom<(&HistoricalTupleLedger, &SharedSettingsSnapshot, u64)> for HistoricalLedgerState {
    type Error = ShellStateError;
    /// Cold bounded copy; does not bind, classify, flush or query a recorder.
    fn try_from(
        (ledger, settings, cut): (&HistoricalTupleLedger, &SharedSettingsSnapshot, u64),
    ) -> Result<Self, Self::Error> {
        ensure(ledger.retained.len() <= RETAINED_TUPLES, "oi.ledger.count")?;
        let mut state = Self {
            schema_version: Self::SCHEMA_VERSION,
            settings: settings.clone(),
            capture: ledger.capture.clone(),
            retained_len: ledger.retained.len(),
            retained: [None; RETAINED_TUPLES],
            greatest_period_end_us: ledger.greatest_period_end_us,
        };
        for (slot, row) in state.retained.iter_mut().zip(&ledger.retained) {
            *slot = Some((*row).into());
        }
        state.validate(settings, cut)?;
        Ok(state)
    }
}
impl TryFrom<(HistoricalLedgerState, &SharedSettingsSnapshot, u64)> for HistoricalTupleLedger {
    type Error = ShellStateError;
    /// Cold construction only after complete fixed metadata/row validation.
    fn try_from(
        (state, settings, cut): (HistoricalLedgerState, &SharedSettingsSnapshot, u64),
    ) -> Result<Self, Self::Error> {
        state.validate(settings, cut)?;
        Ok(Self {
            capture: state.capture,
            retained: state
                .retained
                .into_iter()
                .flatten()
                .map(Into::into)
                .collect(),
            greatest_period_end_us: state.greatest_period_end_us,
        })
    }
}

#[cfg(test)]
#[path = "continuation_spec.rs"]
mod spec;
