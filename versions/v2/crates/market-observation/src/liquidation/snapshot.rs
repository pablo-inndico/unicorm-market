//! Fixed public read model; validation never recalculates market metrics.
use super::{
    LIQUIDATION_FORMULA_VERSION, LiquidationDetails, LiquidationOrderSide, LiquidationWindowView,
    MAX_LIQUIDATION_SAMPLES,
};
use crate::{
    DataClass, IdentityProvenance, LimitationCode as L, LimitationSet, MarketFamily,
    ObservationAvailability as A, ObservationFamily, ObservationHeader, ProviderSampleIdentity,
    SourceRoute, VenueId,
};

/// Last enriched input, distinct from the latest legacy or rejected raw input.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiquidationSnapshotFact {
    pub details: LiquidationDetails,
    pub sample: ProviderSampleIdentity,
    pub limitations: LimitationSet,
}

impl LiquidationSnapshotFact {
    /// Reconstruct the fixed direct-input header without inventing provenance.
    pub fn header(&self) -> ObservationHeader {
        ObservationHeader::new(
            DataClass::DirectMarketEvent,
            ObservationFamily::ForcedLiquidation,
            self.sample,
            self.limitations.iter(),
        )
    }
}

/// Immutable owner output, not a Settings DTO or an additional reducer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiquidationObservationSnapshot {
    pub schema_version: u16,
    pub settings_revision: u64,
    pub settings_fingerprint: u64,
    pub owner_generation: u64,
    pub latest: Option<LiquidationSnapshotFact>,
    pub window: LiquidationWindowView,
}

impl LiquidationObservationSnapshot {
    /// Check typed shape and authority, without recomputing totals or rates.
    pub fn is_valid(&self) -> bool {
        let v = &self.window;
        let known = |limits: LimitationSet| LimitationSet::from_codes(limits.iter()) == limits;
        let common_blocked = v.limitations.iter().any(|code| {
            !matches!(
                code,
                L::PartialProviderCoverage | L::PayloadIdentityMissing | L::StaleInput
            )
        });
        if self.schema_version != 1
            || self.settings_revision == 0
            || v.formula_version != LIQUIDATION_FORMULA_VERSION
            || v.window_us == 0
            || v.retained_samples > MAX_LIQUIDATION_SAMPLES
            || v.sides[0].side != LiquidationOrderSide::Buy
            || v.sides[1].side != LiquidationOrderSide::Sell
            || v.sides[0].samples.checked_add(v.sides[1].samples) != Some(v.retained_samples)
            || !known(v.limitations)
            || !v.limitations.contains(L::PartialProviderCoverage)
            || v.availability == A::Authoritative
            || (v.availability == A::Partial && v.retained_samples == 0)
            || (common_blocked && v.availability != A::Unavailable)
            || (v.limitations.contains(L::StaleInput)
                && !matches!(v.availability, A::Stale | A::Unavailable))
        {
            return false;
        }
        match (v.first_receive_time_us, v.last_receive_time_us) {
            (Some(first), Some(last)) => {
                if v.retained_samples == 0
                    || first == 0
                    || first > last
                    || last > v.assessed_at_us
                    || v.assessed_at_us - first >= v.window_us
                    || v.covered_span_us != last - first
                    || (v.retained_samples == 1 && (first != last || v.covered_span_us != 0))
                    || v.last_input_receive_time_us
                        .is_none_or(|input| input < last)
                {
                    return false;
                }
            }
            (None, None) if v.retained_samples == 0 && v.covered_span_us == 0 => {}
            _ => return false,
        }
        if v.last_input_receive_time_us
            .is_some_and(|input| input == 0 || input > v.assessed_at_us)
        {
            return false;
        }
        match v.source {
            Some(source) => {
                if source.venue != VenueId::Binance
                    || source.market_family != MarketFamily::UsdM
                    || source.route != SourceRoute::ForcedLiquidation
                    || source.provenance == IdentityProvenance::CompatibilityRoute
                    || source.source_generation == 0
                    || source.source_generation != self.owner_generation
                    || source.settings_revision != self.settings_revision
                    || source.settings_fingerprint != self.settings_fingerprint
                    || v.last_input_receive_time_us.is_none()
                    || v.availability == A::Warming
                {
                    return false;
                }
            }
            None => {
                if v.retained_samples != 0
                    || v.last_input_receive_time_us.is_some()
                    || self.latest.is_some()
                    || !matches!(v.availability, A::Warming | A::Unavailable)
                    || (v.availability == A::Unavailable && !common_blocked)
                {
                    return false;
                }
            }
        }
        if self.latest.is_some_and(|last| {
            !known(last.limitations)
                || !last.details.matches_header(&last.header())
                || Some(last.sample.source) != v.source
                || v.last_input_receive_time_us
                    .is_none_or(|input| last.sample.receive_time_us > input)
        }) {
            return false;
        }
        v.sides.iter().all(|side| {
            let blocked = side.limitations.iter().any(|code| {
                !matches!(
                    code,
                    L::PartialProviderCoverage
                        | L::PayloadIdentityMissing
                        | L::ZeroDenominator
                        | L::ArithmeticOverflow
                )
            });
            let no_numbers = v.availability != A::Partial || blocked || side.samples == 0;
            known(side.limitations)
                && v.limitations
                    .iter()
                    .all(|code| side.limitations.contains(code))
                && [side.notional, side.intensity]
                    .into_iter()
                    .flatten()
                    .all(|value| value.is_finite() && !value.is_sign_negative())
                && (!no_numbers || (side.notional.is_none() && side.intensity.is_none()))
                && (side.intensity.is_none()
                    || (side.notional.is_some()
                        && v.covered_span_us > 0
                        && !side.limitations.contains(L::ZeroDenominator)
                        && !side.limitations.contains(L::ArithmeticOverflow)))
        })
    }
}

#[cfg(test)]
#[path = "snapshot_spec.rs"]
mod spec;
