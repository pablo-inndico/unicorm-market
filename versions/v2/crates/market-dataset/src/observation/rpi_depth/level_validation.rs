//! Bounded duplicate checks; sorting scratch never changes encoded level order.
use v2_runtime_core::ExactBookLevel;

pub(super) fn valid_levels(levels: &[ExactBookLevel], snapshot: bool) -> bool {
    if levels.len() > 2_000 {
        return false;
    }
    if levels.is_empty() {
        return true;
    }
    // Sort only bounded scratch; preserve the caller's encoded level order.
    let mut prices = [v2_runtime_core::PriceTicks(0); 2_000];
    for (slot, level) in prices.iter_mut().zip(levels) {
        if level.price.0 <= 0
            || if snapshot {
                level.quantity.0 <= 0
            } else {
                level.quantity.0 < 0
            }
        {
            return false;
        }
        *slot = level.price;
    }
    let prices = &mut prices[..levels.len()];
    prices.sort_unstable();
    prices.windows(2).all(|pair| pair[0] != pair[1])
}
