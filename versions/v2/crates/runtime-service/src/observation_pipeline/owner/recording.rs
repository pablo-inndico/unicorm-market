//! Optional capture branch; canonical processing never waits for recorder I/O.
use crate::observation_pipeline::{
    mapper::ObservationWorkItem, open_interest_owner::OpenInterestWorkResult,
    reference_owner::ReferenceOwnerUpdate, rpi_trade::RpiTradeState,
};
use v2_market_dataset::ObservationAdmission;
use v2_market_observation::{ObservationFamily, RpiReducerOutcome};

pub(super) fn persist(
    item: &ObservationWorkItem,
    rpi: &RpiTradeState,
    rpi_outcome: Option<RpiReducerOutcome>,
    reference_update: Option<ReferenceOwnerUpdate>,
    open_interest_work: OpenInterestWorkResult,
) {
    let rpi_updated = matches!(
        rpi_outcome,
        Some(RpiReducerOutcome::Applied | RpiReducerOutcome::AppliedOverflow)
    );
    if let Some(recorder) = item.capture_binding.recorder().filter(|_| {
        !matches!(
            item.observation.header.family,
            ObservationFamily::ForcedLiquidation
                | ObservationFamily::GlobalAccountRatio
                | ObservationFamily::TopTraderAccountRatio
                | ObservationFamily::TopTraderPositionRatio
        )
    }) {
        let outcome = if let Some(context) = open_interest_work.context {
            recorder.try_record_open_interest_with_input_context(
                item.observation,
                open_interest_work.metrics,
                context,
                item.settings.clone(),
                Some(input_context(
                    item,
                    rpi,
                    rpi_outcome,
                    open_interest_work.quality_application,
                )),
            )
        } else {
            recorder.try_record_with_input_context_lazy(
                reference_update.map_or(item.observation, |update| update.observation),
                item.settings.clone(),
                reference_update.map(|update| update.context),
                || Some(input_context(item, rpi, rpi_outcome, None)),
                || {
                    if rpi_updated {
                        rpi.metrics().into()
                    } else {
                        Box::new([])
                    }
                },
            )
        };
        debug_assert!(matches!(
            outcome,
            ObservationAdmission::Accepted
                | ObservationAdmission::Full
                | ObservationAdmission::Disconnected
                | ObservationAdmission::Unavailable
        ));
    }
}

fn input_context(
    item: &ObservationWorkItem,
    rpi: &RpiTradeState,
    outcome: Option<RpiReducerOutcome>,
    quality_application: Option<v2_market_dataset::RecordedQualityApplication>,
) -> v2_market_dataset::RecordedInputContext {
    v2_market_dataset::RecordedInputContext {
        recorded_at_us: crate::now_us(),
        point: item.point.recorded_provenance(item),
        rpi: outcome.and_then(|value| rpi.record_context(value)),
        quality_application,
    }
}
#[cfg(test)]
#[path = "recording_spec.rs"]
mod spec;
