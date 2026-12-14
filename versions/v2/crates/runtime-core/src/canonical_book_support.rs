use std::collections::BTreeMap;

use crate::{
    BookLevel, ExactBookLevel, InstrumentGrid, PriceTicks, QuantityLots,
    canonical_book::CANONICAL_BOOK_LEVELS,
};

pub(crate) fn deep_depleted(snapshot_levels: usize, retained_levels: usize) -> bool {
    snapshot_levels == CANONICAL_BOOK_LEVELS
        && retained_levels.saturating_mul(10) < snapshot_levels.saturating_mul(9)
}

pub(crate) fn normalize_side(
    levels: &[ExactBookLevel],
) -> Result<BTreeMap<PriceTicks, QuantityLots>, ()> {
    let mut result = BTreeMap::new();
    for level in levels {
        validate_level(*level)?;
        if level.quantity.0 == 0 {
            result.remove(&level.price);
        } else {
            result.insert(level.price, level.quantity);
        }
    }
    Ok(result)
}

pub(crate) fn normalize_updates(
    updates: &[ExactBookLevel],
) -> Result<Vec<(PriceTicks, QuantityLots)>, ()> {
    updates
        .iter()
        .map(|update| {
            validate_level(*update)?;
            Ok((update.price, update.quantity))
        })
        .collect()
}

pub(crate) fn normalize_view_levels(
    grid: InstrumentGrid,
    levels: &[BookLevel],
) -> Option<Vec<ExactBookLevel>> {
    levels
        .iter()
        .map(|level| {
            grid.normalize_level(*level)
                .ok()
                .map(|normalized| ExactBookLevel {
                    price: normalized.price,
                    quantity: normalized.quantity,
                })
        })
        .collect()
}

fn validate_level(level: ExactBookLevel) -> Result<(), ()> {
    if level.price.0 <= 0 || level.quantity.0 < 0 {
        return Err(());
    }
    Ok(())
}

pub(crate) fn apply_exact_updates(
    side: &mut BTreeMap<PriceTicks, QuantityLots>,
    updates: &[(PriceTicks, QuantityLots)],
    undo: &mut BTreeMap<PriceTicks, Option<QuantityLots>>,
) {
    for (price, quantity) in updates {
        undo.entry(*price)
            .or_insert_with(|| side.get(price).copied());
        if quantity.0 == 0 {
            side.remove(price);
        } else {
            side.insert(*price, *quantity);
        }
    }
}

pub(crate) fn trim_canonical(side: &mut BTreeMap<PriceTicks, QuantityLots>, asks: bool) {
    while side.len() > CANONICAL_BOOK_LEVELS {
        let key = if asks {
            side.keys().next_back().copied()
        } else {
            side.keys().next().copied()
        };
        if let Some(key) = key {
            side.remove(&key);
        }
    }
}

pub(crate) fn trim_canonical_with_undo(
    side: &mut BTreeMap<PriceTicks, QuantityLots>,
    asks: bool,
    undo: &mut BTreeMap<PriceTicks, Option<QuantityLots>>,
) {
    while side.len() > CANONICAL_BOOK_LEVELS {
        let key = if asks {
            side.keys().next_back().copied()
        } else {
            side.keys().next().copied()
        };
        if let Some(key) = key {
            undo.entry(key).or_insert_with(|| side.get(&key).copied());
            side.remove(&key);
        }
    }
}

pub(crate) fn rollback(
    side: &mut BTreeMap<PriceTicks, QuantityLots>,
    undo: BTreeMap<PriceTicks, Option<QuantityLots>>,
) {
    for (price, quantity) in undo {
        match quantity {
            Some(quantity) => {
                side.insert(price, quantity);
            }
            None => {
                side.remove(&price);
            }
        }
    }
}

pub(crate) fn rank_exact_levels(
    side: &BTreeMap<PriceTicks, QuantityLots>,
    asks: bool,
    limit: usize,
) -> Vec<ExactBookLevel> {
    let level = |(price, quantity): (&PriceTicks, &QuantityLots)| ExactBookLevel {
        price: *price,
        quantity: *quantity,
    };
    if asks {
        side.iter().take(limit).map(level).collect()
    } else {
        side.iter().rev().take(limit).map(level).collect()
    }
}

pub(crate) fn is_crossed(
    bids: &BTreeMap<PriceTicks, QuantityLots>,
    asks: &BTreeMap<PriceTicks, QuantityLots>,
) -> bool {
    matches!((bids.keys().next_back(), asks.keys().next()), (Some(bid), Some(ask)) if bid >= ask)
}

pub(crate) fn coverage(observed: usize, requested: usize) -> u16 {
    if requested == 0 {
        return 0;
    }
    ((observed.min(requested) as u64 * 10_000) / requested as u64) as u16
}

pub(crate) fn checksum(
    bids: &BTreeMap<PriceTicks, QuantityLots>,
    asks: &BTreeMap<PriceTicks, QuantityLots>,
) -> u64 {
    #[cfg(test)]
    crate::canonical_book::incremental_spec::note_scan(bids.len() + asks.len());
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for (side, levels) in [(0_u64, bids), (1_u64, asks)] {
        hash = fnv(hash, side);
        for (price, quantity) in levels {
            hash = fnv(hash, price.0 as u64);
            hash = fnv(hash, quantity.0 as u64);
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
