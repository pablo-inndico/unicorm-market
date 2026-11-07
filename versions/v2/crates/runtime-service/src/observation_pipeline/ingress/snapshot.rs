use v2_market_observation::ObservationFamily;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct FamilyIngressSnapshot {
    pub(crate) family: ObservationFamily,
    pub(crate) capacity: usize,
    pub(crate) depth: usize,
    pub(crate) high_water: usize,
    pub(crate) drops: u64,
    pub(crate) loss_boundaries: usize,
    pub(crate) lineage_overflow: u64,
    pub(crate) authoritative: bool,
    pub(crate) fair_service_turns: u64,
    pub(crate) generation: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ObservationIngressSnapshot {
    pub(super) families: Box<[FamilyIngressSnapshot]>,
}

impl ObservationIngressSnapshot {
    pub(crate) fn family(&self, family: ObservationFamily) -> Option<&FamilyIngressSnapshot> {
        self.families.iter().find(|value| value.family == family)
    }
}
