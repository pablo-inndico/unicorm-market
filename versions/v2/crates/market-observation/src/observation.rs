use crate::{
    BasisContractType, DataClass, HistoricalOpenInterestPeriod, LimitationCode, LimitationSet,
    OBSERVATION_SCHEMA_VERSION, ObservationFamily, OpenInterestSourceQuality, ProviderBasisPeriod,
    ProviderBasisRecordKind, ProviderReportedValueUnit, ProviderSampleIdentity,
    ReferenceSourceQuality,
};
use v2_runtime_core::{BaseQuantity, PriceQuotePerBase, Ratio, UnixMicros};

/// Aggressor direction retained without provider-specific flags.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TradeSide {
    Buy,
    Sell,
}

/// Existing accepted facts that can cross the compatibility seam by value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ObservationPayload {
    GlobalAccountRatioDetails(crate::positioning::GlobalAccountRatioDetails),
    GlobalAccountQuality(crate::positioning::quality::GlobalAccountQuality),
    ExecutedTrade {
        side: TradeSide,
        price: PriceQuotePerBase,
        total_quantity: BaseQuantity,
    },
    ExecutedTradeRpi {
        side: TradeSide,
        buyer_is_maker: bool,
        price: PriceQuotePerBase,
        total_quantity: BaseQuantity,
        non_rpi_quantity: Option<BaseQuantity>,
    },
    ReferencePrice {
        mark_price: PriceQuotePerBase,
        index_price: Option<PriceQuotePerBase>,
        estimated_settle_price: Option<PriceQuotePerBase>,
        funding_rate: Option<Ratio>,
        next_funding_time_us: Option<UnixMicros>,
    },
    CurrentOpenInterest {
        open_interest_base: BaseQuantity,
        requested_cadence_us: u64,
        observed_cadence_us: Option<u64>,
        rate_limited: bool,
    },
    HistoricalOpenInterest {
        open_interest_compatibility_base: BaseQuantity,
        provider_reported_value: f64,
        provider_value_unit: ProviderReportedValueUnit,
        period: HistoricalOpenInterestPeriod,
        request_started_us: UnixMicros,
        request_sequence: u64,
        late_by_us: u64,
    },
    ForcedLiquidation {
        side: TradeSide,
        price: PriceQuotePerBase,
        original_quantity: BaseQuantity,
        filled_quantity: BaseQuantity,
        partial_coverage: bool,
    },
    ForcedLiquidationDetails(crate::liquidation::LiquidationDetails),
    /// Local assessment metadata; never a provider event or market contribution.
    LiquidationAssessment {
        ordinal: u64,
    },
    FundingPolicy {
        adjusted_rate_cap: Ratio,
        adjusted_rate_floor: Ratio,
        funding_interval_hours: u32,
    },
    ProviderBasis {
        contract_type: BasisContractType,
        period: ProviderBasisPeriod,
        period_start_us: UnixMicros,
        index_price: PriceQuotePerBase,
        futures_price: PriceQuotePerBase,
        absolute_basis: PriceQuotePerBase,
        basis_rate: Ratio,
        annualized_basis_rate: Option<Ratio>,
        provider_period_revision: Option<u64>,
        record_kind: ProviderBasisRecordKind,
        is_new_value: bool,
        closed_at_confirmation: bool,
    },
    ReferenceCheckpoint {
        timer_us: UnixMicros,
    },
    ReferenceSourceQuality(ReferenceSourceQuality),
    OpenInterestSourceQuality(OpenInterestSourceQuality),
    TopTraderAccountRatioDetails(crate::positioning::top_account::TopTraderAccountRatioDetails),
    TopTraderAccountQuality(crate::positioning::top_account::quality::TopTraderAccountQuality),
    TopTraderPositionRatioDetails(crate::positioning::top_position::TopTraderPositionRatioDetails),
    TopTraderPositionQuality(crate::positioning::top_position::quality::TopTraderPositionQuality),
}

/// Common immutable metadata for every typed observation payload.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ObservationHeader {
    pub schema_version: u32,
    pub data_class: DataClass,
    pub family: ObservationFamily,
    pub sample: ProviderSampleIdentity,
    pub limitations: LimitationSet,
}

impl ObservationHeader {
    #[must_use]
    pub fn new(
        data_class: DataClass,
        family: ObservationFamily,
        sample: ProviderSampleIdentity,
        limitations: impl IntoIterator<Item = LimitationCode>,
    ) -> Self {
        Self {
            schema_version: OBSERVATION_SCHEMA_VERSION,
            data_class,
            family,
            sample,
            limitations: LimitationSet::from_codes(limitations),
        }
    }
}

/// Typed observation value; payload types remain source-specific Rust types.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Observation<T> {
    pub header: ObservationHeader,
    pub payload: T,
}

impl<T> Observation<T> {
    #[must_use]
    pub const fn new(header: ObservationHeader, payload: T) -> Self {
        Self { header, payload }
    }
}

impl ObservationPayload {
    /// Ownership family required by this concrete typed payload.
    #[must_use]
    pub const fn family(self) -> ObservationFamily {
        match self {
            Self::TopTraderPositionRatioDetails(_) | Self::TopTraderPositionQuality(_) => {
                ObservationFamily::TopTraderPositionRatio
            }
            Self::TopTraderAccountRatioDetails(_) | Self::TopTraderAccountQuality(_) => {
                ObservationFamily::TopTraderAccountRatio
            }
            Self::GlobalAccountRatioDetails(_) | Self::GlobalAccountQuality(_) => {
                ObservationFamily::GlobalAccountRatio
            }
            Self::ExecutedTrade { .. } | Self::ExecutedTradeRpi { .. } => {
                ObservationFamily::ExecutedTrade
            }
            Self::ReferencePrice { .. } => ObservationFamily::ReferencePrice,
            Self::CurrentOpenInterest { .. } => ObservationFamily::CurrentOpenInterest,
            Self::HistoricalOpenInterest { .. } => ObservationFamily::HistoricalOpenInterest,
            Self::ForcedLiquidation { .. } => ObservationFamily::ForcedLiquidation,
            Self::ForcedLiquidationDetails(_) | Self::LiquidationAssessment { .. } => {
                ObservationFamily::ForcedLiquidation
            }
            Self::FundingPolicy { .. } => ObservationFamily::FundingPolicy,
            Self::ProviderBasis { .. } | Self::ReferenceCheckpoint { .. } => {
                ObservationFamily::ProviderBasis
            }
            Self::ReferenceSourceQuality(value) => value.family,
            Self::OpenInterestSourceQuality(value) => value.family,
        }
    }

    /// Provenance class required by this concrete typed payload.
    #[must_use]
    pub const fn data_class(self) -> DataClass {
        match self {
            Self::TopTraderPositionRatioDetails(_) => DataClass::ProviderAggregateSample,
            Self::TopTraderPositionQuality(_) => DataClass::QualityMetadata,
            Self::TopTraderAccountRatioDetails(_) => DataClass::ProviderAggregateSample,
            Self::TopTraderAccountQuality(_) => DataClass::QualityMetadata,
            Self::GlobalAccountRatioDetails(_) => DataClass::ProviderAggregateSample,
            Self::ExecutedTrade { .. }
            | Self::ExecutedTradeRpi { .. }
            | Self::ForcedLiquidation { .. } => DataClass::DirectMarketEvent,
            Self::ForcedLiquidationDetails(_) => DataClass::DirectMarketEvent,
            Self::ReferencePrice { .. }
            | Self::CurrentOpenInterest { .. }
            | Self::HistoricalOpenInterest { .. }
            | Self::FundingPolicy { .. }
            | Self::ProviderBasis { .. } => DataClass::ProviderAggregateSample,
            Self::ReferenceCheckpoint { .. } => DataClass::V2DerivedMetric,
            Self::GlobalAccountQuality(_)
            | Self::ReferenceSourceQuality(_)
            | Self::OpenInterestSourceQuality(_)
            | Self::LiquidationAssessment { .. } => DataClass::QualityMetadata,
        }
    }
}

/// Heterogeneous typed value admitted by the shared observation router.
pub type TypedObservation = Observation<ObservationPayload>;

#[cfg(test)]
#[test]
fn liquidation_assessment_is_small_quality_metadata_not_a_market_fact() {
    let marker = ObservationPayload::LiquidationAssessment { ordinal: 1 };
    assert_eq!(marker.family(), ObservationFamily::ForcedLiquidation);
    assert_eq!(marker.data_class(), DataClass::QualityMetadata);
    println!(
        "LIQUIDATION_ASSESSMENT_LAYOUT payload={} observation={}",
        std::mem::size_of::<ObservationPayload>(),
        std::mem::size_of::<TypedObservation>()
    );
}
