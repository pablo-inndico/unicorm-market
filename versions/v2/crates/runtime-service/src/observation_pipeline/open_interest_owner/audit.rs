use v2_market_observation::LimitationCode;

use super::OpenInterestOwner;
use crate::observation_pipeline::open_interest_audit::HistoricalAuditItem;

impl OpenInterestOwner {
    pub(crate) fn sync_audit_totals(&mut self, accepted: u64, dropped: u64, unbound: u64) {
        let newly_accepted = accepted.saturating_sub(self.audit_accounted);
        self.audit_accounted = self.audit_accounted.max(accepted);
        self.history.received_rows = self.history.received_rows.saturating_add(newly_accepted);
        self.history.settings_mismatch_rows = self
            .history
            .settings_mismatch_rows
            .saturating_add(newly_accepted);
        self.history.lost_rows = self.history.lost_rows.saturating_add(newly_accepted);
        if dropped > 0 || unbound > 0 {
            self.history
                .source_limitations
                .insert(LimitationCode::AdmissionLoss);
        }
    }

    #[cfg(test)]
    pub(crate) fn apply_audit(&mut self, mut item: HistoricalAuditItem) {
        self.apply_audit_in_place(&mut item);
    }

    /// The caller owns this item across unwind; uncertain transfers are marked
    /// unaccounted before releasing its original binding, never replayed.
    pub(crate) fn apply_audit_in_place(&mut self, item: &mut HistoricalAuditItem) {
        self.apply_audit_observed(item, || {});
    }

    pub(crate) fn apply_audit_observed(
        &mut self,
        item: &mut HistoricalAuditItem,
        observe: impl FnOnce(),
    ) {
        let receive_time_us = item
            .disposition
            .as_ref()
            .map(|value| value.receive_time_us)
            .or_else(|| item.lineage.as_ref().map(|value| value.receive_time_us))
            .unwrap_or(0);
        if receive_time_us != 0
            && self.history.last_receive_time_us != 0
            && receive_time_us != self.history.last_receive_time_us
        {
            self.history.observed_cadence_us =
                Some(receive_time_us.abs_diff(self.history.last_receive_time_us));
        }
        self.history.last_receive_time_us = self.history.last_receive_time_us.max(receive_time_us);
        let source_generation = item
            .disposition
            .as_ref()
            .map(|value| value.source_generation)
            .or_else(|| item.lineage.as_ref().map(|value| value.source_generation))
            .unwrap_or(0);
        self.history.source_generation = self.history.source_generation.max(source_generation);
        let (Some(token), Some(recorder)) = (item.binding.id(), item.binding.recorder()) else {
            return;
        };
        if recorder.base_capture_run_id() != token {
            return;
        }
        if let Some(disposition) = item.disposition.take() {
            let kind_code = disposition.kind_code;
            let outcome = recorder.try_record_historical_disposition_accounted(disposition);
            if outcome.retention == v2_market_dataset::ObservationLossRetention::Unaccounted {
                item.binding.note_disposition_overflow(kind_code);
            }
        }
        observe();
        if let Some(lineage) = item.lineage.take() {
            let outcome = recorder.try_record_loss_accounted(
                v2_market_observation::ObservationFamily::HistoricalOpenInterest,
                lineage,
            );
            if outcome.retention == v2_market_dataset::ObservationLossRetention::Unaccounted {
                item.binding.note_lineage_overflow();
            }
        }
    }
}
