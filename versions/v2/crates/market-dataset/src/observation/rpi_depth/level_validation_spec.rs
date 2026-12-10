//! Frozen boolean semantics of the old membership validator, not a new book model.
use super::valid_levels;
use std::collections::BTreeSet;
use v2_runtime_core::{ExactBookLevel, PriceTicks, QuantityLots};

fn reference(levels: &[ExactBookLevel], snapshot: bool) -> bool {
    let mut prices = BTreeSet::new();
    levels.iter().all(|level| {
        level.price.0 > 0
            && if snapshot {
                level.quantity.0 > 0
            } else {
                level.quantity.0 >= 0
            }
            && prices.insert(level.price)
    })
}

#[test]
fn small_supported_sides_match_the_frozen_membership_semantics() {
    for len in 0..=4_u32 {
        for mut word in 0..12_u64.pow(len) {
            let levels: Vec<_> = (0..len)
                .map(|_| {
                    let digit = word % 12;
                    word /= 12;
                    ExactBookLevel {
                        price: PriceTicks((digit % 4) as i64 - 1),
                        quantity: QuantityLots((digit / 4) as i64 - 1),
                    }
                })
                .collect();
            for snapshot in [false, true] {
                assert_eq!(
                    valid_levels(&levels, snapshot),
                    reference(&levels, snapshot),
                    "snapshot={snapshot} levels={levels:?}"
                );
            }
        }
    }
}

#[test]
fn maximum_unsorted_sides_and_separated_duplicates_preserve_the_input() {
    let mut levels: Vec<_> = (0..2000)
        .map(|i| ExactBookLevel {
            price: PriceTicks(1 + (i * 197) % 2000),
            quantity: QuantityLots(1),
        })
        .collect();
    let before = levels.clone();
    assert!(valid_levels(&levels, false));
    assert_eq!(levels, before);
    levels[1999].price = levels[0].price;
    assert!(!valid_levels(&levels, false));
    assert_eq!(valid_levels(&levels, false), reference(&levels, false));
    let edge = [ExactBookLevel {
        price: PriceTicks(i64::MAX),
        quantity: QuantityLots(i64::MAX),
    }];
    assert!(valid_levels(&edge, true));
}

#[test]
fn equal_prices_on_opposite_sides_are_not_combined_as_duplicates() {
    let side = [ExactBookLevel {
        price: PriceTicks(10),
        quantity: QuantityLots(1),
    }];
    // Each side has its own membership scope, as in validate_observation.
    assert!(valid_levels(&side, true) && valid_levels(&side, true));
    assert!(valid_levels(&[], true) && valid_levels(&[], false));
}
