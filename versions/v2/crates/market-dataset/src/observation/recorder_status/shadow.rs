use std::sync::atomic::Ordering;

use super::{ObservationLossRetention, RecorderStatus, saturating_increment};
use crate::observation::{
    HistoricalOpenInterestDisposition, HistoricalOpenInterestDispositionKind,
    ObservationLossLineage,
};

impl RecorderStatus {
    pub(super) fn shadow_loss(&self, lineage: &ObservationLossLineage) -> ObservationLossRetention {
        let Ok(mut shadow) = self.full_capture_losses.try_lock() else {
            saturating_increment(&self.full_capture_lineage_overflow);
            return ObservationLossRetention::Overflow;
        };
        if shadow.len() == self.loss_shadow_capacity {
            saturating_increment(&self.full_capture_lineage_overflow);
            ObservationLossRetention::Overflow
        } else {
            shadow.push_back(lineage.clone());
            ObservationLossRetention::Exact
        }
    }

    pub(crate) fn shadow_disposition(
        &self,
        disposition: &HistoricalOpenInterestDisposition,
        kind: HistoricalOpenInterestDispositionKind,
    ) -> ObservationLossRetention {
        let Ok(mut shadow) = self.full_capture_dispositions.try_lock() else {
            saturating_increment(&self.full_capture_disposition_overflow[kind.index()]);
            return ObservationLossRetention::Overflow;
        };
        if shadow.len() == self.historical_audit_capacity {
            saturating_increment(&self.full_capture_disposition_overflow[kind.index()]);
            ObservationLossRetention::Overflow
        } else {
            shadow.push_back(disposition.clone());
            ObservationLossRetention::Exact
        }
    }

    pub(crate) fn full_capture_lineage(
        &self,
    ) -> Result<(Vec<ObservationLossLineage>, u64), String> {
        let losses = self
            .full_capture_losses
            .lock()
            .map_err(|_| "full-capture loss shadow lock")?
            .iter()
            .cloned()
            .collect();
        Ok((
            losses,
            self.full_capture_lineage_overflow.load(Ordering::Acquire),
        ))
    }

    pub(crate) fn full_capture_dispositions(
        &self,
    ) -> Result<
        (
            Vec<HistoricalOpenInterestDisposition>,
            [u64; HistoricalOpenInterestDispositionKind::COUNT],
        ),
        String,
    > {
        let dispositions = self
            .full_capture_dispositions
            .lock()
            .map_err(|_| "full-capture disposition shadow lock")?
            .iter()
            .cloned()
            .collect();
        let overflow = std::array::from_fn(|index| {
            self.full_capture_disposition_overflow[index].load(Ordering::Acquire)
        });
        Ok((dispositions, overflow))
    }
}
