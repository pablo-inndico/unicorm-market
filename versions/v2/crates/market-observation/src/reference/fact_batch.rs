use super::{
    CurrentFundingFact, EstimatedSettlementPriceFact, FundingPolicyAdjustmentSample,
    IndexPriceFact, MarkPriceFact, PerpetualTradePriceFact, ReferenceFact, ReferenceFactBatch,
    SpotTradePriceFact,
};
use crate::{LimitationCode, ObservationPayload, SourceRoute, TypedObservation};

impl ReferenceFactBatch {
    /// Projects typed facts without parsing provider bytes or changing identity.
    #[must_use]
    pub fn from_observation(observation: &TypedObservation) -> Option<Self> {
        if observation.header.family != observation.payload.family()
            || observation.header.data_class != observation.payload.data_class()
        {
            return None;
        }
        let mut batch = Self {
            items: [None; 4],
            len: 0,
        };
        let identity = observation.header.sample;
        match observation.payload {
            ObservationPayload::ExecutedTrade {
                side,
                price,
                total_quantity,
            }
            | ObservationPayload::ExecutedTradeRpi {
                side,
                price,
                total_quantity,
                ..
            } => {
                let mut limitations = observation.header.limitations;
                limitations.insert(LimitationCode::ProviderAggregatedExecution);
                match identity.source.route {
                    SourceRoute::SpotPublicTrade => {
                        batch.push(ReferenceFact::SpotTrade(SpotTradePriceFact {
                            identity,
                            side,
                            price,
                            quantity: total_quantity,
                            limitations,
                        }))
                    }
                    SourceRoute::FuturesPublicTrade => {
                        batch.push(ReferenceFact::PerpetualTrade(PerpetualTradePriceFact {
                            identity,
                            side,
                            price,
                            quantity: total_quantity,
                            limitations,
                        }))
                    }
                    _ => return None,
                }
            }
            ObservationPayload::ReferencePrice {
                mark_price,
                index_price,
                estimated_settle_price,
                funding_rate,
                next_funding_time_us,
            } => {
                batch.push(ReferenceFact::Mark(MarkPriceFact {
                    identity,
                    price: mark_price,
                }));
                if let Some(price) = index_price {
                    batch.push(ReferenceFact::Index(IndexPriceFact { identity, price }));
                }
                if let Some(price) = estimated_settle_price {
                    batch.push(ReferenceFact::EstimatedSettlement(
                        EstimatedSettlementPriceFact { identity, price },
                    ));
                }
                if funding_rate.is_some() || next_funding_time_us.is_some() {
                    batch.push(ReferenceFact::CurrentFunding(CurrentFundingFact {
                        identity,
                        funding_rate,
                        next_funding_time_us,
                    }));
                }
            }
            ObservationPayload::GlobalAccountQuality(_)
            | ObservationPayload::TopTraderPositionRatioDetails(_)
            | ObservationPayload::TopTraderPositionQuality(_)
            | ObservationPayload::TopTraderAccountRatioDetails(_)
            | ObservationPayload::TopTraderAccountQuality(_)
            | ObservationPayload::GlobalAccountRatioDetails(_)
            | ObservationPayload::CurrentOpenInterest { .. }
            | ObservationPayload::HistoricalOpenInterest { .. }
            | ObservationPayload::ForcedLiquidation { .. }
            | ObservationPayload::ForcedLiquidationDetails(_)
            | ObservationPayload::LiquidationAssessment { .. }
            | ObservationPayload::ProviderBasis { .. }
            | ObservationPayload::ReferenceCheckpoint { .. }
            | ObservationPayload::ReferenceSourceQuality(_)
            | ObservationPayload::OpenInterestSourceQuality(_) => return None,
            ObservationPayload::FundingPolicy {
                adjusted_rate_cap,
                adjusted_rate_floor,
                funding_interval_hours,
            } => batch.push(ReferenceFact::FundingPolicy(
                FundingPolicyAdjustmentSample {
                    identity,
                    adjusted_rate_cap,
                    adjusted_rate_floor,
                    funding_interval_hours,
                },
            )),
        }
        Some(batch)
    }

    #[must_use]
    pub const fn len(&self) -> usize {
        self.len as usize
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[must_use]
    pub fn get(&self, index: usize) -> Option<&ReferenceFact> {
        self.items.get(index).and_then(Option::as_ref)
    }

    pub fn iter(&self) -> impl Iterator<Item = &ReferenceFact> {
        self.items[..self.len()].iter().flatten()
    }

    fn push(&mut self, value: ReferenceFact) {
        let index = self.len();
        debug_assert!(index < self.items.len());
        self.items[index] = Some(value);
        self.len += 1;
    }
}
