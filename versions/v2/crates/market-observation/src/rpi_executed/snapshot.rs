use super::*;

impl RpiExecutedReducer {
    #[must_use]
    pub fn snapshot(&self) -> RpiExecutedSnapshot {
        let now = self.last_receive_time_us;
        let limitations = LimitationSet::from_codes(
            [
                (self.missing_non_rpi > 0).then_some(LimitationCode::MissingNonRpiQuantity),
                (now < self.capacity_loss_until_us).then_some(LimitationCode::ReducerCapacityLoss),
                (now < self.overflow_until_us
                    || self.arithmetic.gaps > 0
                    || self.arithmetic.invalid)
                    .then_some(LimitationCode::ArithmeticOverflow),
            ]
            .into_iter()
            .flatten(),
        );
        let exact = limitations.is_empty();
        let quantity = metric_snapshot(
            MetricId::RpiExecutedQuantity,
            FormulaId::RpiExecutedQuantityV2,
            MeasurementUnit::BaseQuantity,
            self.window_us,
            exact.then_some(self.arithmetic.rpi_quantity),
            now,
            if now == 0 {
                ObservationAvailability::Warming
            } else if exact {
                ObservationAvailability::Authoritative
            } else {
                ObservationAvailability::Partial
            },
            limitations,
        );
        let (share_value, share_availability, share_limitations) = if !exact {
            (None, ObservationAvailability::Partial, limitations)
        } else if self.arithmetic.total_quantity > 0.0 {
            (
                Some(self.arithmetic.rpi_quantity / self.arithmetic.total_quantity),
                ObservationAvailability::Authoritative,
                LimitationSet::default(),
            )
        } else if now == 0 {
            (
                None,
                ObservationAvailability::Warming,
                LimitationSet::default(),
            )
        } else {
            (
                None,
                ObservationAvailability::Partial,
                LimitationSet::from_codes([LimitationCode::ZeroDenominator]),
            )
        };
        RpiExecutedSnapshot {
            quantity,
            share: metric_snapshot(
                MetricId::RpiExecutedShare,
                FormulaId::RpiExecutedShareV2,
                MeasurementUnit::Fraction,
                self.window_us,
                share_value,
                now,
                share_availability,
                share_limitations,
            ),
            total_quantity: self.arithmetic.total_quantity,
            retained_samples: self.values.len(),
            non_rpi_covered_samples: self.covered_non_rpi,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn metric_snapshot(
    metric: MetricId,
    formula: FormulaId,
    unit: MeasurementUnit,
    window_us: u64,
    value: Option<f64>,
    observed_at_us: u64,
    availability: ObservationAvailability,
    limitations: LimitationSet,
) -> MetricSnapshot {
    MetricSnapshot {
        identity: MetricIdentity::new(metric, formula, unit, window_us)
            .expect("reducer window is positive"),
        value,
        observed_at_us,
        availability,
        limitations,
    }
}
