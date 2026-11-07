use std::{collections::BTreeMap, sync::Arc};

use v2_runtime_core::{ExactBookLevel, InstrumentGrid, PriceTicks, QuantityLots};

use super::{
    contract::{RpiDepthBookSnapshot, RpiDepthDelta, RpiDepthObservation, RpiDepthSnapshot},
    lineage::{RpiDepthApplyOutcome, RpiDepthLossCause, RpiDepthLossLineage},
};

const MAX_RPI_BOOK_LEVELS: usize = 1_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RpiDepthBookError {
    InvalidCapacity,
}

pub struct RpiDepthBook {
    capacity: usize,
    bids: BTreeMap<PriceTicks, QuantityLots>,
    asks: BTreeMap<PriceTicks, QuantityLots>,
    current: Option<RpiDepthBookSnapshot>,
    generation_high_water: u64,
    snapshot_update_id: u64,
    last_update_id: u64,
    apply_ordinal: u64,
    awaiting_snapshot_overlap: bool,
}

impl RpiDepthBook {
    pub fn new(capacity: usize) -> Result<Self, RpiDepthBookError> {
        if !(1..=MAX_RPI_BOOK_LEVELS).contains(&capacity) {
            return Err(RpiDepthBookError::InvalidCapacity);
        }
        Ok(Self {
            capacity,
            bids: BTreeMap::new(),
            asks: BTreeMap::new(),
            current: None,
            generation_high_water: 0,
            snapshot_update_id: 0,
            last_update_id: 0,
            apply_ordinal: 0,
            awaiting_snapshot_overlap: true,
        })
    }

    pub fn apply(&mut self, observation: RpiDepthObservation) -> RpiDepthApplyOutcome {
        self.apply_ref(&observation)
    }

    pub fn apply_ref(&mut self, observation: &RpiDepthObservation) -> RpiDepthApplyOutcome {
        match observation {
            RpiDepthObservation::Snapshot(value) => self.apply_snapshot(value),
            RpiDepthObservation::Delta(value) => self.apply_delta(value),
        }
    }

    #[must_use]
    pub fn snapshot(&self) -> Option<RpiDepthBookSnapshot> {
        self.current.clone()
    }

    fn apply_snapshot(&mut self, value: &RpiDepthSnapshot) -> RpiDepthApplyOutcome {
        let generation = value.identity.source_generation;
        if generation <= self.generation_high_water {
            return RpiDepthApplyOutcome::StaleGeneration;
        }
        if value.apply_ordinal != 0
            || value.last_update_id == 0
            || value.grid.validate().is_err()
            || !valid_snapshot_side(&value.bids)
            || !valid_snapshot_side(&value.asks)
        {
            self.generation_high_water = self.generation_high_water.max(generation);
            self.invalidate();
            return RpiDepthApplyOutcome::Rejected(RpiDepthLossLineage::snapshot(
                RpiDepthLossCause::InvalidSnapshot,
                generation,
                value.last_update_id,
                value.apply_ordinal,
                value.transport_receive_time_us,
                value.admission_time_us,
            ));
        }
        self.bids = collect_snapshot(&value.bids);
        self.asks = collect_snapshot(&value.asks);
        trim(&mut self.bids, false, self.capacity);
        trim(&mut self.asks, true, self.capacity);
        self.generation_high_water = generation;
        self.snapshot_update_id = value.last_update_id;
        self.last_update_id = value.last_update_id;
        self.apply_ordinal = 0;
        self.awaiting_snapshot_overlap = true;
        self.refresh(
            value.identity,
            value.event_time_us,
            value.transport_receive_time_us,
            value.admission_time_us,
            value.grid,
            value.provider_hides_crossed_levels,
        );
        RpiDepthApplyOutcome::AppliedSnapshot
    }

    fn apply_delta(&mut self, value: &RpiDepthDelta) -> RpiDepthApplyOutcome {
        let generation = value.identity.source_generation;
        if generation < self.generation_high_water {
            return RpiDepthApplyOutcome::StaleGeneration;
        }
        let Some(current) = self.current.as_ref() else {
            return self.reject_delta(value, RpiDepthLossCause::SequenceGap);
        };
        if generation != self.generation_high_water {
            return self.reject_delta(value, RpiDepthLossCause::SequenceGap);
        }
        let expected_ordinal = self.apply_ordinal.saturating_add(1);
        if value.apply_ordinal < expected_ordinal {
            return self.reject_delta(value, RpiDepthLossCause::DuplicateOrdinal);
        }
        if value.apply_ordinal > expected_ordinal {
            return self.reject_delta(value, RpiDepthLossCause::ApplyOrdinalGap);
        }
        if value.grid != current.grid {
            return self.reject_delta(value, RpiDepthLossCause::GridChanged);
        }
        let continuous = if self.awaiting_snapshot_overlap {
            value.first_update_id <= self.snapshot_update_id
                && value.final_update_id >= self.snapshot_update_id
        } else {
            value.final_update_id > self.last_update_id
                && value.previous_final_update_id == self.last_update_id
        };
        if !continuous {
            return self.reject_delta(value, RpiDepthLossCause::SequenceGap);
        }
        if !valid_update_side(&value.bids) || !valid_update_side(&value.asks) {
            return self.reject_delta(value, RpiDepthLossCause::InvalidLevel);
        }
        apply_updates(&mut self.bids, &value.bids);
        apply_updates(&mut self.asks, &value.asks);
        trim(&mut self.bids, false, self.capacity);
        trim(&mut self.asks, true, self.capacity);
        self.last_update_id = value.final_update_id;
        self.apply_ordinal = value.apply_ordinal;
        self.awaiting_snapshot_overlap = false;
        self.refresh(
            value.identity,
            value.event_time_us,
            value.transport_receive_time_us,
            value.admission_time_us,
            value.grid,
            current.provider_hides_crossed_levels,
        );
        RpiDepthApplyOutcome::AppliedDelta
    }

    fn reject_delta(
        &mut self,
        value: &RpiDepthDelta,
        cause: RpiDepthLossCause,
    ) -> RpiDepthApplyOutcome {
        let loss = RpiDepthLossLineage::delta(
            cause,
            self.last_update_id,
            self.snapshot_update_id,
            value.identity.source_generation,
            value.apply_ordinal,
            value.previous_final_update_id,
            value.first_update_id,
            value.final_update_id,
            value.transport_receive_time_us,
            value.admission_time_us,
        );
        self.generation_high_water = self
            .generation_high_water
            .max(value.identity.source_generation);
        self.invalidate();
        RpiDepthApplyOutcome::Rejected(loss)
    }

    fn invalidate(&mut self) {
        self.current = None;
        self.bids.clear();
        self.asks.clear();
    }

    #[allow(clippy::too_many_arguments)]
    fn refresh(
        &mut self,
        identity: crate::SourceIdentity,
        event_time_us: u64,
        transport_receive_time_us: u64,
        admission_time_us: u64,
        grid: InstrumentGrid,
        provider_hides_crossed_levels: bool,
    ) {
        let bids: Arc<[ExactBookLevel]> = rank(&self.bids, false, self.capacity).into();
        let asks: Arc<[ExactBookLevel]> = rank(&self.asks, true, self.capacity).into();
        self.current = Some(RpiDepthBookSnapshot {
            identity,
            snapshot_update_id: self.snapshot_update_id,
            last_update_id: self.last_update_id,
            apply_ordinal: self.apply_ordinal,
            event_time_us,
            transport_receive_time_us,
            admission_time_us,
            grid,
            retained_bid_levels: bids.len(),
            retained_ask_levels: asks.len(),
            checksum: checksum(&bids, &asks),
            bids,
            asks,
            provider_hides_crossed_levels,
        });
    }
}

fn valid_snapshot_side(levels: &[ExactBookLevel]) -> bool {
    levels.iter().all(|level| level.quantity.0 > 0) && unique_prices(levels)
}

fn valid_update_side(levels: &[ExactBookLevel]) -> bool {
    levels.iter().all(|level| level.quantity.0 >= 0) && unique_prices(levels)
}

fn unique_prices(levels: &[ExactBookLevel]) -> bool {
    let mut prices = BTreeMap::new();
    levels
        .iter()
        .all(|level| prices.insert(level.price, ()).is_none())
}

fn collect_snapshot(levels: &[ExactBookLevel]) -> BTreeMap<PriceTicks, QuantityLots> {
    levels
        .iter()
        .map(|level| (level.price, level.quantity))
        .collect()
}

fn apply_updates(side: &mut BTreeMap<PriceTicks, QuantityLots>, updates: &[ExactBookLevel]) {
    for level in updates {
        if level.quantity.0 == 0 {
            side.remove(&level.price);
        } else {
            side.insert(level.price, level.quantity);
        }
    }
}

fn trim(side: &mut BTreeMap<PriceTicks, QuantityLots>, asks: bool, capacity: usize) {
    while side.len() > capacity {
        let price = if asks {
            side.keys().next_back().copied()
        } else {
            side.keys().next().copied()
        };
        if let Some(price) = price {
            side.remove(&price);
        }
    }
}

fn rank(
    side: &BTreeMap<PriceTicks, QuantityLots>,
    asks: bool,
    limit: usize,
) -> Vec<ExactBookLevel> {
    let map = |(price, quantity): (&PriceTicks, &QuantityLots)| ExactBookLevel {
        price: *price,
        quantity: *quantity,
    };
    if asks {
        side.iter().take(limit).map(map).collect()
    } else {
        side.iter().rev().take(limit).map(map).collect()
    }
}

fn checksum(bids: &[ExactBookLevel], asks: &[ExactBookLevel]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for (side, levels) in [(0_u64, bids), (1_u64, asks)] {
        hash = fnv(hash, side);
        for level in levels {
            hash = fnv(hash, level.price.0 as u64);
            hash = fnv(hash, level.quantity.0 as u64);
        }
    }
    hash
}

fn fnv(mut hash: u64, value: u64) -> u64 {
    for byte in value.to_le_bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    hash
}
