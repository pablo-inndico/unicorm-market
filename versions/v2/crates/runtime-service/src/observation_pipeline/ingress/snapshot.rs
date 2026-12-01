use super::{FamilyTelemetry, Ordering};
use v2_market_observation::ObservationFamily;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct FamilyIngressSnapshot {
    pub(crate) family: ObservationFamily,
    pub(crate) capacity: usize,
    pub(crate) depth: usize,
    pub(crate) high_water: usize,
    pub(crate) drops: u64,
    pub(crate) rejected_count: u64,
    pub(crate) rejected_generation: u64,
    pub(crate) loss_boundaries: usize,
    pub(crate) lineage_overflow: u64,
    pub(crate) authoritative: bool,
    pub(crate) fair_service_turns: u64,
    pub(crate) generation: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ObservationIngressSnapshot {
    pub(crate) market: Option<super::trade_currency::physical::MarketRead>,
    pub(crate) point_currency: Option<super::point_currency::PointCurrencyRead>,
    pub(crate) trade_currency: Option<super::trade_currency::TradeCurrencySnapshot>,
    pub(super) families: Box<[FamilyIngressSnapshot]>,
}

impl ObservationIngressSnapshot {
    pub(crate) fn family(&self, family: ObservationFamily) -> Option<&FamilyIngressSnapshot> {
        self.families.iter().find(|value| value.family == family)
    }
}

impl FamilyTelemetry {
    pub(super) fn snapshot(&self, family: ObservationFamily) -> FamilyIngressSnapshot {
        let drops = self.drops.load(Ordering::Relaxed);
        let lineage_overflow = self.lineage_overflow.load(Ordering::Relaxed);
        let rejected_count = self.refusals.count.load(Ordering::Relaxed);
        FamilyIngressSnapshot {
            family,
            capacity: self.capacity,
            depth: self.depth.load(Ordering::Relaxed),
            high_water: self.high_water.load(Ordering::Relaxed),
            drops: drops.saturating_add(rejected_count),
            rejected_count,
            rejected_generation: self.refusals.generation.load(Ordering::Relaxed),
            loss_boundaries: self
                .loss_boundaries
                .load(Ordering::Relaxed)
                .saturating_add(self.refusals.boundaries.load(Ordering::Relaxed)),
            lineage_overflow: lineage_overflow
                .saturating_add(self.refusals.overflow.load(Ordering::Relaxed)),
            authoritative: drops == 0
                && lineage_overflow == 0
                && !self.poisoned.load(Ordering::Acquire),
            fair_service_turns: self.fair_service_turns.load(Ordering::Relaxed),
            generation: self.generation.load(Ordering::Acquire),
        }
    }
}
