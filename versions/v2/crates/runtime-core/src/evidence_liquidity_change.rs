use crate::{ExactBookLevel, InstrumentGrid, QuantityLots};

#[derive(Default)]
pub(crate) struct SideChange {
    pub(crate) net: f64,
    pub(crate) additions: f64,
    pub(crate) reductions: f64,
    pub(crate) best_addition: f64,
    pub(crate) best_reduction: f64,
}

pub(crate) fn side_change(
    previous: &[ExactBookLevel],
    current: &[ExactBookLevel],
    levels: usize,
    grid: InstrumentGrid,
) -> SideChange {
    let mut result = SideChange::default();
    for (index, prior) in previous.iter().take(levels).enumerate() {
        let current_quantity = current
            .iter()
            .take(levels)
            .find(|level| level.price.0 == prior.price.0)
            .map_or(QuantityLots(0), |level| level.quantity);
        let prior_display = grid.level(prior.price, prior.quantity);
        let current_display = grid.level(prior.price, current_quantity);
        record_change(
            &mut result,
            index,
            prior_display.price,
            current_display.quantity - prior_display.quantity,
        );
    }
    for (index, current) in current.iter().take(levels).enumerate() {
        if !previous
            .iter()
            .take(levels)
            .any(|level| level.price.0 == current.price.0)
        {
            let display = grid.level(current.price, current.quantity);
            record_change(&mut result, index, display.price, display.quantity);
        }
    }
    result
}

pub(crate) fn rank_coverage(observed: usize, requested: usize) -> u16 {
    ((observed.min(requested) as u64 * 10_000) / requested.max(1) as u64) as u16
}

fn record_change(result: &mut SideChange, index: usize, price: f64, quantity_change: f64) {
    let quote = price * quantity_change;
    result.net += quote;
    if quote >= 0.0 {
        result.additions += quote;
        if index == 0 {
            result.best_addition += quote;
        }
    } else {
        result.reductions += -quote;
        if index == 0 {
            result.best_reduction += -quote;
        }
    }
}
