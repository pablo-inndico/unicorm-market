//! Actual cold shell state, separate from the domain's retained contribution stream.
use super::RpiTradeState;
use crate::observation_pipeline::shell_state::ShellStateError;
use v2_market_observation::{
    FamilyCoverage, MetricSnapshot, RpiContinuationCursor, RpiContinuationError,
    RpiContinuationHeader, RpiContinuationRow, RpiRestoreBuilder,
};
use v2_runtime_core::SharedSettingsSnapshot;
pub(in crate::observation_pipeline) mod codec;
#[cfg(test)]
pub(in crate::observation_pipeline) mod control_spec;
mod validation;

/// Fixed metadata plus the complete immutable Settings handle; not a durable seed.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::observation_pipeline) struct RpiShellState {
    pub schema_version: u32,
    pub settings: SharedSettingsSnapshot,
    pub domain: Option<RpiContinuationHeader>,
    pub latest: Option<[MetricSnapshot; 2]>,
    pub coverage: Option<FamilyCoverage>,
    pub generation: u64,
}
impl RpiShellState {
    pub const SCHEMA_VERSION: u32 = 2;
}

/// Weak original-range cursor. Consume through completion to check terminal control.
/// No full reducer clone, source fence, native queues or archive authority is held.
pub(in crate::observation_pipeline) struct RpiShellCapture {
    pub state: RpiShellState,
    cursor: Option<RpiContinuationCursor>,
    offset: usize,
    done: bool,
}
impl RpiShellCapture {
    /// Retain the original stored deadline even after terminal iteration.
    pub(in crate::observation_pipeline) fn validate(&self) -> Result<(), RpiContinuationError> {
        self.cursor
            .as_ref()
            .map_or(Ok(()), RpiContinuationCursor::validate)
    }
    /// Only the owning actor calls this; no cursor-owning handle is returned.
    pub(in crate::observation_pipeline) fn cancel(&self) {
        if let Some(cursor) = &self.cursor {
            cursor.cancel();
        }
    }
}
impl TryFrom<(&RpiTradeState, &SharedSettingsSnapshot, u64)> for RpiShellCapture {
    type Error = ShellStateError;
    fn try_from(
        (owner, settings, cut): (&RpiTradeState, &SharedSettingsSnapshot, u64),
    ) -> Result<Self, Self::Error> {
        let cursor = owner
            .reducer
            .as_ref()
            .map(|r| r.begin_continuation(settings, cut))
            .transpose()?;
        let state = RpiShellState {
            schema_version: RpiShellState::SCHEMA_VERSION,
            settings: settings.clone(),
            domain: cursor.as_ref().map(|c| *c.header()),
            latest: owner.latest,
            coverage: owner.coverage,
            generation: owner.generation,
        };
        validation::state(&state, settings, cut)?;
        Ok(Self {
            state,
            cursor,
            offset: 0,
            done: false,
        })
    }
}
impl Iterator for RpiShellCapture {
    type Item = Result<RpiContinuationRow, RpiContinuationError>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let Some(cursor) = &self.cursor else {
            self.done = true;
            return None;
        };
        if self.offset < cursor.header().retained_samples {
            let result = cursor.read(self.offset);
            self.offset += 1;
            self.done = result.is_err();
            return Some(result);
        }
        self.done = true;
        cursor.validate().err().map(Err)
    }
}
impl std::iter::FusedIterator for RpiShellCapture {}

impl TryFrom<(RpiShellCapture, &SharedSettingsSnapshot, u64)> for RpiTradeState {
    type Error = ShellStateError;
    /// Consume the complete capture, including terminal control validation.
    fn try_from(
        (capture, settings, cut): (RpiShellCapture, &SharedSettingsSnapshot, u64),
    ) -> Result<Self, Self::Error> {
        Self::try_from((capture.state.clone(), settings, cut, capture))
    }
}

impl<I> TryFrom<(RpiShellState, &SharedSettingsSnapshot, u64, I)> for RpiTradeState
where
    I: IntoIterator<Item = Result<RpiContinuationRow, RpiContinuationError>>,
{
    type Error = ShellStateError;
    /// Cold and transactional: validate fixed metadata first, then consume every row
    /// and terminal error before exposing the owner. Never refresh or reapply trades.
    fn try_from(
        (state, settings, cut, rows): (RpiShellState, &SharedSettingsSnapshot, u64, I),
    ) -> Result<Self, Self::Error> {
        validation::state(&state, settings, cut)?;
        let mut builder = state
            .domain
            .map(|h| RpiRestoreBuilder::new(h, settings, cut))
            .transpose()?;
        for row in rows {
            let row = row?;
            builder
                .as_mut()
                .ok_or(ShellStateError::Invalid("rpi.rows.disabled"))?
                .push(row)?;
        }
        let reducer = builder.map(RpiRestoreBuilder::finish).transpose()?;
        Ok(Self {
            facts: super::facts::TradeFacts::new(settings),
            settings: settings.clone(),
            latest_fact: None,
            restored_currency_unknown: true,
            recording_ordinal: None,
            reducer,
            latest: state.latest,
            coverage: state.coverage,
            generation: state.generation,
        })
    }
}

#[cfg(test)]
#[path = "continuation_spec.rs"]
mod spec;
