mod arithmetic;
#[cfg(test)]
mod arithmetic_profile_spec;
#[cfg(test)]
mod arithmetic_spec;
mod backing;
pub mod continuation;
mod exact_sum;
mod snapshot;

use v2_runtime_core::{BaseQuantity, DurationMicros, MeasurementUnit, UnixMicros};

use crate::{
    BoundedReducer, FormulaId, LimitationCode, LimitationSet, MetricId, MetricIdentity,
    MetricSnapshot, ObservationAvailability,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RpiExecutedTrade {
    pub sequence: u64,
    pub receive_time_us: UnixMicros,
    pub total_quantity: BaseQuantity,
    pub non_rpi_quantity: Option<BaseQuantity>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RpiReducerOutcome {
    Applied,
    AppliedOverflow,
    RejectedInvalid,
    RejectedOrder,
    RejectedGeneration,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RpiExecutedSnapshot {
    pub quantity: MetricSnapshot,
    pub share: MetricSnapshot,
    /// Retained subtotal; metric authority is carried separately above.
    pub total_quantity: BaseQuantity,
    pub retained_samples: usize,
    pub non_rpi_covered_samples: usize,
}

#[derive(Clone, Copy, Debug)]
struct Contribution {
    receive_time_us: UnixMicros,
    total_quantity: BaseQuantity,
    rpi_quantity: Option<BaseQuantity>,
    missing_provider_quantity: bool,
}

#[derive(Clone, Debug)]
pub struct RpiExecutedReducer {
    window_us: DurationMicros,
    capacity: usize,
    values: backing::ContributionRing,
    arithmetic: arithmetic::ArithmeticState,
    missing_non_rpi: usize,
    covered_non_rpi: usize,
    last_sequence: Option<u64>,
    last_receive_time_us: UnixMicros,
    capacity_loss_until_us: UnixMicros,
    overflow_until_us: UnixMicros,
}

impl RpiExecutedReducer {
    pub fn new(window_us: DurationMicros, capacity: usize) -> Option<Self> {
        (window_us > 0 && capacity > 0).then(|| Self {
            window_us,
            capacity,
            values: backing::ContributionRing::new(capacity),
            arithmetic: arithmetic::ArithmeticState::default(),
            missing_non_rpi: 0,
            covered_non_rpi: 0,
            last_sequence: None,
            last_receive_time_us: 0,
            capacity_loss_until_us: 0,
            overflow_until_us: 0,
        })
    }

    pub fn apply(&mut self, input: RpiExecutedTrade) -> RpiReducerOutcome {
        if !valid(&input) {
            return RpiReducerOutcome::RejectedInvalid;
        }
        if self
            .last_sequence
            .is_some_and(|last| input.sequence <= last)
            || input.receive_time_us < self.last_receive_time_us
        {
            return RpiReducerOutcome::RejectedOrder;
        }
        self.evict_expired(input.receive_time_us);
        self.reserve_slot();
        self.arithmetic.refresh();
        self.last_sequence = Some(input.sequence);
        self.last_receive_time_us = input.receive_time_us;
        let rpi = input
            .non_rpi_quantity
            .map(|non_rpi| input.total_quantity - non_rpi);
        if !self
            .arithmetic
            .try_add(input.total_quantity, rpi.unwrap_or_default())
        {
            self.overflow_until_us = self
                .overflow_until_us
                .max(input.receive_time_us.saturating_add(self.window_us));
            self.arithmetic.gaps += 1;
            self.push(Contribution {
                receive_time_us: input.receive_time_us,
                total_quantity: 0.0,
                rpi_quantity: None,
                missing_provider_quantity: false,
            });
            return RpiReducerOutcome::AppliedOverflow;
        }
        self.push(Contribution {
            receive_time_us: input.receive_time_us,
            total_quantity: input.total_quantity,
            rpi_quantity: rpi,
            missing_provider_quantity: rpi.is_none(),
        });
        if rpi.is_none() {
            self.missing_non_rpi += 1;
        } else {
            self.covered_non_rpi += 1;
        }
        RpiReducerOutcome::Applied
    }

    fn reserve_slot(&mut self) {
        if self.values.len() == self.capacity
            && let Some(evicted) = self.values.pop_front()
        {
            self.remove(evicted);
            self.capacity_loss_until_us = self
                .capacity_loss_until_us
                .max(evicted.receive_time_us.saturating_add(self.window_us));
        }
    }

    fn push(&mut self, value: Contribution) {
        self.values.push_back(value);
    }

    fn evict_expired(&mut self, now_us: UnixMicros) {
        let cutoff = now_us.saturating_sub(self.window_us);
        while self
            .values
            .front()
            .is_some_and(|value| value.receive_time_us <= cutoff)
        {
            let value = self.values.pop_front().expect("front was present");
            self.remove(value);
        }
    }

    fn remove(&mut self, value: Contribution) {
        self.arithmetic.remove(value);
        match value.rpi_quantity {
            Some(_) => {
                self.covered_non_rpi = self.covered_non_rpi.saturating_sub(1);
            }
            None if value.missing_provider_quantity => {
                self.missing_non_rpi = self.missing_non_rpi.saturating_sub(1);
            }
            None => {}
        }
    }

    fn clear(&mut self) {
        self.values.clear();
        self.arithmetic = arithmetic::ArithmeticState::default();
        self.missing_non_rpi = 0;
        self.covered_non_rpi = 0;
        self.last_sequence = None;
        self.last_receive_time_us = 0;
        self.capacity_loss_until_us = 0;
        self.overflow_until_us = 0;
    }
}

impl BoundedReducer<RpiExecutedTrade> for RpiExecutedReducer {
    type Snapshot = RpiExecutedSnapshot;

    fn apply(&mut self, input: RpiExecutedTrade) {
        let _ = RpiExecutedReducer::apply(self, input);
    }

    fn snapshot(&self) -> Self::Snapshot {
        RpiExecutedReducer::snapshot(self)
    }

    fn reset(&mut self) {
        self.clear();
    }

    fn capacity(&self) -> usize {
        self.capacity
    }
}

fn valid(input: &RpiExecutedTrade) -> bool {
    input.sequence > 0
        && input.receive_time_us > 0
        && input.total_quantity.is_finite()
        && input.total_quantity >= 0.0
        && input
            .non_rpi_quantity
            .is_none_or(|value| value.is_finite() && value >= 0.0 && value <= input.total_quantity)
}
