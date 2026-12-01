use super::*;
use v2_market_dataset::{RecordedRpiContext, RecordedRpiOutcome};

impl RpiTradeState {
    pub(in crate::observation_pipeline) fn record_context(
        &self,
        outcome: RpiReducerOutcome,
    ) -> Option<RecordedRpiContext> {
        let outcome = match outcome {
            RpiReducerOutcome::Applied => RecordedRpiOutcome::Applied,
            RpiReducerOutcome::AppliedOverflow => RecordedRpiOutcome::AppliedOverflow,
            _ => return None,
        };
        let [quantity, share] = self.latest?;
        (self.generation != 0).then_some(RecordedRpiContext {
            window_us: quantity.identity.window_us,
            capacity: self
                .settings
                .candidate()
                .observation_policy
                .high_rate_queue_capacity
                .checked_mul(32)?,
            application_ordinal: self.recording_ordinal,
            quantity_formula: quantity.identity.formula,
            share_formula: share.identity.formula,
            outcome,
        })
    }
}

#[cfg(test)]
#[path = "recording_spec.rs"]
mod spec;
