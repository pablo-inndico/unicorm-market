//! Original compatibility constructor; live parsing sets the captured socket route.
use super::{
    AdapterPairIdentity, AggregateTradeCompanion, AggregateTradeIdentityProvenance,
    AggregateTradeRejection, BaseQuantity, FuturesMarketFamily, PriceQuotePerBase, UnixMicros,
};
impl AggregateTradeCompanion {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        market_family: FuturesMarketFamily,
        identity_provenance: AggregateTradeIdentityProvenance,
        payload_identity_missing: bool,
        pair: &str,
        aggregate_id: u64,
        event_time_us: UnixMicros,
        receive_time_us: UnixMicros,
        price: PriceQuotePerBase,
        total_quantity: BaseQuantity,
        non_rpi_quantity: Option<BaseQuantity>,
        buyer_is_maker: bool,
        source_generation: u64,
        source_revision: u64,
        source_fingerprint: u64,
    ) -> Result<Self, AggregateTradeRejection> {
        let pair = AdapterPairIdentity::new(pair)?;
        if aggregate_id == 0 || source_generation == 0 {
            return Err(AggregateTradeRejection::InvalidTradeIdentity);
        }
        if receive_time_us < event_time_us || !price.is_finite() || price <= 0.0 {
            return Err(AggregateTradeRejection::InvalidPrice);
        }
        if !total_quantity.is_finite()
            || total_quantity < 0.0
            || non_rpi_quantity
                .is_some_and(|value| !value.is_finite() || value < 0.0 || value > total_quantity)
        {
            return Err(AggregateTradeRejection::InvalidQuantity);
        }
        Ok(Self {
            route: crate::FuturesStreamRoute::Market,
            market_family,
            identity_provenance,
            payload_identity_missing,
            pair,
            aggregate_id,
            event_time_us,
            receive_time_us,
            price,
            total_quantity,
            non_rpi_quantity,
            buyer_is_maker,
            source_generation,
            source_revision,
            source_fingerprint,
        })
    }
}
