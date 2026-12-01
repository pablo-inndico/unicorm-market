use super::*;

impl ObservationIngress {
    pub(crate) fn snapshot(&self) -> ObservationIngressSnapshot {
        self.snapshot_observed(|| {})
    }

    pub(super) fn snapshot_observed(&self, observer: impl FnOnce()) -> ObservationIngressSnapshot {
        let mut trade_poisoned = false;
        let mut point_poisoned = [false; 2];
        let (mut point_currency, (market, trade_currency, mut families)) =
            point_currency::PointCurrency::snapshot_with(&self.point_currency, || {
                self.trade_currency.snapshot_with_market(|| {
                    observer();
                    self.partitions
                        .iter()
                        .map(|value| {
                            if value.family == ObservationFamily::ExecutedTrade {
                                trade_poisoned = value.telemetry.poisoned.load(Ordering::Acquire);
                            }
                            match value.family {
                                ObservationFamily::ReferencePrice => {
                                    point_poisoned[0] =
                                        value.telemetry.poisoned.load(Ordering::Acquire)
                                }
                                ObservationFamily::CurrentOpenInterest => {
                                    point_poisoned[1] =
                                        value.telemetry.poisoned.load(Ordering::Acquire)
                                }
                                _ => {}
                            }
                            value.telemetry.snapshot(value.family)
                        })
                        .collect::<Box<[_]>>()
                })
            });
        point_currency.market_epoch =
            market.and_then(|read| read.known(v2_market_observation::MarketFamily::UsdM));
        // Unscopable accounting failure cannot certify any selected trade input.
        // Physical knowledge remains independent and is never discarded here.
        let trade_currency = trade_currency.filter(|_| {
            !trade_poisoned
                && families
                    .iter()
                    .find(|row| row.family == ObservationFamily::ExecutedTrade)
                    .is_some_and(|row| row.lineage_overflow == 0)
        });
        if let Some(row) = families
            .iter_mut()
            .find(|row| row.family == ObservationFamily::ExecutedTrade)
        {
            row.authoritative = trade_currency.is_some_and(|state| state.clean())
                && row.lineage_overflow == 0
                && !trade_poisoned;
        }
        for (poisoned, role) in point_poisoned.into_iter().zip([
            point_currency::PointRole::Mark,
            point_currency::PointRole::Oi,
        ]) {
            if poisoned {
                point_currency.invalidate(role);
            }
        }
        ObservationIngressSnapshot {
            market,
            point_currency: Some(point_currency),
            trade_currency,
            families,
        }
    }
}
