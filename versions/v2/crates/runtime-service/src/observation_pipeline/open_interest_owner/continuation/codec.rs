//! Complete OI domain, independent history, ledger and audit baseline.
use super::super::history::continuation::{HistoricalLedgerRow, HistoricalLedgerState};
use super::{OpenInterestShellState, validation};
use crate::observation_pipeline::shell_state::codec::*;
use v2_market_dataset::BaseCaptureRunId;
use v2_market_observation::{
    HistoricalOpenInterestDatasetStatus, HistoricalOpenInterestPeriod,
    OpenInterestContinuationState, OpenInterestPolicy, PairIdentity,
};

record!(HistoricalLedgerRow {
    pair: PairIdentity,
    period: HistoricalOpenInterestPeriod,
    period_end_us: u64,
    open_interest_bits: u64,
    provider_value_bits: u64
});
record!(HistoricalLedgerState {
    schema_version: u32, settings: v2_runtime_core::SharedSettingsSnapshot, capture: Option<BaseCaptureRunId>,
    retained_len: usize, retained: [Option<HistoricalLedgerRow>;30], greatest_period_end_us: u64,
});
record!(OpenInterestShellState {
    schema_version: u32,
    settings: v2_runtime_core::SharedSettingsSnapshot,
    domain: OpenInterestContinuationState,
    policy: OpenInterestPolicy,
    history: HistoricalOpenInterestDatasetStatus,
    enabled: bool,
    assessed_at_us: u64,
    history_ledger: HistoricalLedgerState,
    audit_accounted: u64,
});
fn validate(
    s: &OpenInterestShellState,
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    cut: u64,
) -> Result<()> {
    if s.schema_version != 1
        || s.domain.schema_version != 1
        || s.domain.snapshot.schema_version != 1
        || s.history_ledger.schema_version != 1
    {
        return Err(CodecError::Invalid("schema1 OI"));
    }
    let _checked = validation::state(s, settings, cut)?;
    s.history_ledger.validate(settings, cut)?;
    Ok(())
}
impl TryFrom<EncodeRequest<'_, OpenInterestShellState>> for usize {
    type Error = CodecError;
    fn try_from(request: EncodeRequest<'_, OpenInterestShellState>) -> Result<Self> {
        validate(request.state, request.settings, request.cut)?;
        put(request)
    }
}
impl TryFrom<DecodeRequest<'_>> for OpenInterestShellState {
    type Error = CodecError;
    fn try_from(request: DecodeRequest<'_>) -> Result<Self> {
        let state = get(&request)?;
        validate(&state, request.settings, request.cut)?;
        Ok(state)
    }
}
#[cfg(test)]
#[path = "codec_spec.rs"]
mod spec;
