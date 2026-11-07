//! Reversible live totals; rounded caches are derived from exact words only.
use super::{Contribution, exact_sum::ExactQuantity};
use v2_runtime_core::BaseQuantity;

#[derive(Clone, Debug, Default)]
pub(super) struct ArithmeticState {
    pub(super) total: ExactQuantity,
    pub(super) rpi: ExactQuantity,
    pub(super) total_quantity: BaseQuantity,
    pub(super) rpi_quantity: BaseQuantity,
    pub(super) gaps: usize,
    pub(super) invalid: bool,
}
impl ArithmeticState {
    /// Both aggregates commit, or both exact words and caches remain unchanged.
    pub(super) fn try_add(&mut self, total: BaseQuantity, rpi: BaseQuantity) -> bool {
        if !self.total.checked_add(total) {
            self.invalid = true;
            return false;
        }
        let Some(next_total) = self.total.rounded() else {
            self.invalid |= !self.total.checked_remove(total);
            return false;
        };
        if !self.rpi.checked_add(rpi) {
            self.invalid = true;
            self.invalid |= !self.total.checked_remove(total);
            return false;
        }
        let Some(next_rpi) = self.rpi.rounded() else {
            self.invalid |= !self.rpi.checked_remove(rpi);
            self.invalid |= !self.total.checked_remove(total);
            return false;
        };
        self.invalid |= self
            .rpi
            .words
            .iter()
            .rev()
            .cmp(self.total.words.iter().rev())
            .is_gt();
        self.total_quantity = next_total;
        self.rpi_quantity = next_rpi;
        true
    }
    pub(super) fn remove(&mut self, value: Contribution) {
        self.invalid |= !self.total.checked_remove(value.total_quantity);
        match value.rpi_quantity {
            Some(rpi) => self.invalid |= !self.rpi.checked_remove(rpi),
            None if !value.missing_provider_quantity => match self.gaps.checked_sub(1) {
                Some(next) => self.gaps = next,
                None => self.invalid = true,
            },
            None => {}
        }
    }
    /// Called once after the existing eviction loop, not for each expired row.
    pub(super) fn refresh(&mut self) {
        match (self.total.rounded(), self.rpi.rounded()) {
            (Some(total), Some(rpi)) => {
                self.total_quantity = total;
                self.rpi_quantity = rpi;
            }
            _ => self.invalid = true,
        }
    }
}
