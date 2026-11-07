use super::LiquidationOwner;
use crate::observation_pipeline::ingress::valid_liquidation_origin;
use crate::observation_pipeline::mapper::ObservationWorkItem;
use std::sync::Arc;
use v2_market_dataset::{LiquidationRecordContext, ObservationAdmission, ObservationRecorderSet};
use v2_market_observation::*;

#[derive(Default)]
pub(super) struct EmissionState {
    pub(super) ordinal: u64,
    pub(super) exhausted: bool,
    pub(super) current: Option<LiquidationRecordContext>,
    pending: bool,
    last_assessment: u64,
    last_refresh: u64,
}
impl EmissionState {
    pub(super) fn observe(&mut self, current: LiquidationRecordContext) {
        self.pending |= self.current.is_none_or(|old| !same_future(old, current));
        self.current = Some(current);
    }
    fn next(&mut self) -> Option<u64> {
        if self.exhausted {
            return None;
        }
        match self.ordinal.checked_add(1) {
            Some(value) => {
                self.ordinal = value;
                Some(value)
            }
            None => {
                self.exhausted = true;
                None
            }
        }
    }
}
fn same_future(mut a: LiquidationRecordContext, mut b: LiquidationRecordContext) -> bool {
    for value in [&mut a, &mut b] {
        value.ordinal = 0;
        value.pre_input_assessed_at_us = 0;
        value.refresh_at_us = 0;
        value.result.assessed_at_us = 0;
    }
    a == b
        && a.result
            .sides
            .into_iter()
            .zip(b.result.sides)
            .all(|(a, b)| {
                a.notional.map(f64::to_bits) == b.notional.map(f64::to_bits)
                    && a.intensity.map(f64::to_bits) == b.intensity.map(f64::to_bits)
            })
}
impl LiquidationOwner {
    #[cfg(test)]
    pub(in crate::observation_pipeline::owner) fn without_derived_for_test(&mut self) {
        self.reducer = None;
        self.latest = None;
    }
    #[cfg(test)]
    pub(in crate::observation_pipeline::owner) fn exhaust_ordinal_for_test(&mut self) {
        self.emission.ordinal = u64::MAX;
    }
    pub(in crate::observation_pipeline::owner) fn apply_and_record(
        &mut self,
        item: &ObservationWorkItem,
        now_us: u64,
        recorder: Option<&ObservationRecorderSet>,
    ) -> bool {
        let valid = item.observation.header.family == ObservationFamily::ForcedLiquidation
            && valid_liquidation_origin(
                &self.settings,
                &item.settings,
                item.observation.header.sample.source,
            );
        let accepted = self.apply(item, now_us);
        if !valid {
            return accepted;
        }
        if !accepted {
            self.persist_timer(recorder);
            return false;
        }
        let Some(mut context) = self.emission.current else {
            // This source still owns exactly one raw attempt without a derived view.
            if let Some(recorder) = recorder {
                let outcome = recorder.try_record(item.observation, item.settings.clone());
                if outcome != ObservationAdmission::Accepted {
                    self.fail_accounting(Some(recorder));
                }
            }
            return true;
        };
        if self.retired_raw {
            if self.emission.pending
                || context.result.assessed_at_us != self.emission.last_assessment
                || context.refresh_at_us != self.emission.last_refresh
            {
                self.emit(None, context, recorder);
            }
            context.pre_input_assessed_at_us = context.result.assessed_at_us;
        }
        self.emit(Some(item.observation), context, recorder);
        true
    }
    pub(in crate::observation_pipeline::owner) fn persist_timer(
        &mut self,
        recorder: Option<&ObservationRecorderSet>,
    ) {
        if self.emission.exhausted {
            self.fail_accounting(recorder);
            return;
        }
        if self.emission.pending {
            if let Some(context) = self.emission.current {
                self.emit(None, context, recorder);
            }
        }
    }
    fn fail_accounting(&self, recorder: Option<&ObservationRecorderSet>) {
        if let Some(recorder) =
            recorder.filter(|r| Arc::ptr_eq(r.settings_snapshot(), &self.settings))
        {
            recorder.mark_accounting_failed(ObservationFamily::ForcedLiquidation);
        }
    }
    fn emit(
        &mut self,
        raw: Option<TypedObservation>,
        mut context: LiquidationRecordContext,
        recorder: Option<&ObservationRecorderSet>,
    ) {
        let Some(ordinal) = self.emission.next() else {
            self.fail_accounting(recorder);
            return;
        };
        context.ordinal = ordinal;
        if let Some(recorder) = recorder {
            let observation = raw.or_else(|| self.marker(context));
            if let Some(observation) = observation {
                let outcome = recorder.try_record_liquidation_lazy(
                    observation,
                    self.settings.clone(),
                    || context,
                );
                if outcome != ObservationAdmission::Accepted {
                    self.fail_accounting(Some(recorder));
                }
            } else {
                self.fail_accounting(Some(recorder));
            }
        }
        self.emission.pending = false;
        self.emission.last_assessment = context.result.assessed_at_us;
        self.emission.last_refresh = context.refresh_at_us;
    }
    fn marker(&self, context: LiquidationRecordContext) -> Option<TypedObservation> {
        let source = SourceIdentity::new(
            VenueId::Binance,
            MarketFamily::UsdM,
            PairIdentity::new(self.settings.pair().as_str()).ok()?,
            SourceRoute::ForcedLiquidation,
            IdentityProvenance::RouteConfigured,
            context.owner_generation,
            self.settings.revision(),
            self.settings.fingerprint(),
        );
        let sample =
            ProviderSampleIdentity::new(source, 0, 0, context.result.assessed_at_us).ok()?;
        Some(Observation::new(
            ObservationHeader::new(
                DataClass::QualityMetadata,
                ObservationFamily::ForcedLiquidation,
                sample,
                [
                    LimitationCode::PartialProviderCoverage,
                    LimitationCode::ProviderNotReported,
                ],
            ),
            ObservationPayload::LiquidationAssessment {
                ordinal: context.ordinal,
            },
        ))
    }
}

#[cfg(test)]
#[path = "emission_spec.rs"]
mod spec;
