use v2_runtime_core::{BaseQuantity, PriceQuotePerBase, Ratio, UnixMicros};

mod divergence;
mod fact_batch;
mod period;
mod state;

pub use divergence::{
    DivergencePolicy, MarkIndexPremiumReducer, PriceDivergenceAssessment, SpotPerpetualBasisReducer,
};
pub use period::{
    AdmittedReferenceFact, BoundaryCheckpointContinuationState, ProviderBasisBoundaryCheckpoint,
    ProviderBasisCandidate, ProviderBasisContinuationState, ProviderBasisPeriodError,
    ProviderBasisPeriodReducer, ProviderBasisPeriodSnapshot, ProviderBasisPolicy,
    ProviderBasisReconciliationAssessment,
};
pub use state::{
    REFERENCE_OBSERVATION_SNAPSHOT_SCHEMA_VERSION, ReferenceContinuationError,
    ReferenceContinuationState, ReferenceObservationReducer, ReferenceObservationSnapshot,
    ReferenceStateError,
};

use crate::{DataClass, IdentityError, LimitationSet, ProviderSampleIdentity, TradeSide};

macro_rules! provider_data_class {
    ($($type_name:ty),+ $(,)?) => {
        $(impl $type_name {
            /// Semantic class owned by this Binance-calculated provider fact.
            #[must_use]
            pub const fn data_class(&self) -> DataClass {
                DataClass::ProviderAggregateSample
            }
        })+
    };
}

/// Accepted Binance Spot aggregate execution retained as direct market data.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpotTradePriceFact {
    pub identity: ProviderSampleIdentity,
    pub side: TradeSide,
    pub price: PriceQuotePerBase,
    pub quantity: BaseQuantity,
    pub limitations: LimitationSet,
}

impl SpotTradePriceFact {
    /// Aggregate executions are direct observations, not individual fills.
    #[must_use]
    pub const fn data_class(&self) -> DataClass {
        DataClass::DirectMarketEvent
    }
}

/// Accepted USD-M perpetual aggregate execution retained as direct market data.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PerpetualTradePriceFact {
    pub identity: ProviderSampleIdentity,
    pub side: TradeSide,
    pub price: PriceQuotePerBase,
    pub quantity: BaseQuantity,
    pub limitations: LimitationSet,
}

impl PerpetualTradePriceFact {
    /// Aggregate executions are direct observations, not individual fills.
    #[must_use]
    pub const fn data_class(&self) -> DataClass {
        DataClass::DirectMarketEvent
    }
}

/// Binance mark price from one accepted reference-price envelope.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarkPriceFact {
    pub identity: ProviderSampleIdentity,
    pub price: PriceQuotePerBase,
}

/// Binance index price from one accepted reference-price envelope.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IndexPriceFact {
    pub identity: ProviderSampleIdentity,
    pub price: PriceQuotePerBase,
}

/// Binance estimated settlement price, retained independently from index price.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EstimatedSettlementPriceFact {
    pub identity: ProviderSampleIdentity,
    pub price: PriceQuotePerBase,
}

/// Current Binance funding rate and the provider's next funding timestamp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurrentFundingFact {
    pub identity: ProviderSampleIdentity,
    pub funding_rate: Option<Ratio>,
    pub next_funding_time_us: Option<UnixMicros>,
}

/// Adjustment-only funding policy reported by `/fapi/v1/fundingInfo`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FundingPolicyAdjustmentSample {
    pub identity: ProviderSampleIdentity,
    pub adjusted_rate_cap: Ratio,
    pub adjusted_rate_floor: Ratio,
    pub funding_interval_hours: u32,
}

/// Provider contract family accepted by the first basis slice.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BasisContractType {
    Perpetual,
}

impl BasisContractType {
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Perpetual => 1,
        }
    }

    pub const fn from_code(code: u8) -> Result<Self, IdentityError> {
        match code {
            1 => Ok(Self::Perpetual),
            _ => Err(IdentityError::UnknownCode),
        }
    }
}

/// Provider aggregation period accepted by the first basis slice.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProviderBasisPeriod {
    FiveMinutes,
}

impl ProviderBasisPeriod {
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::FiveMinutes => 1,
        }
    }

    pub const fn from_code(code: u8) -> Result<Self, IdentityError> {
        match code {
            1 => Ok(Self::FiveMinutes),
            _ => Err(IdentityError::UnknownCode),
        }
    }

    /// Exact provider period duration in canonical microseconds.
    #[must_use]
    pub const fn duration_us(self) -> u64 {
        match self {
            Self::FiveMinutes => 300_000_000,
        }
    }
}

/// Stable record kind inside provider-basis payload schema 1.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProviderBasisRecordKind {
    ValueRevision,
    SameValueConfirmation,
    OutsideRetentionAudit,
}

impl ProviderBasisRecordKind {
    /// Stable persistence code within provider-basis payload schema 1.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::ValueRevision => 1,
            Self::SameValueConfirmation => 2,
            Self::OutsideRetentionAudit => 3,
        }
    }

    /// Decodes a stable record kind and rejects unknown future kinds.
    pub const fn from_code(code: u8) -> Result<Self, IdentityError> {
        match code {
            1 => Ok(Self::ValueRevision),
            2 => Ok(Self::SameValueConfirmation),
            3 => Ok(Self::OutsideRetentionAudit),
            _ => Err(IdentityError::UnknownCode),
        }
    }
}

/// Exact owner-local admission identity persisted for causal replay.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReferenceAdmission {
    pub admission_time_us: UnixMicros,
    pub admission_ordinal: u64,
}

impl ReferenceAdmission {
    pub const fn new(
        admission_time_us: UnixMicros,
        admission_ordinal: u64,
    ) -> Result<Self, IdentityError> {
        if admission_ordinal == 0 {
            return Err(IdentityError::NonCausalTime);
        }
        Ok(Self {
            admission_time_us,
            admission_ordinal,
        })
    }
}

/// Binance five-minute provider basis and its explicit value/confirmation identity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProviderBasisSample {
    pub identity: ProviderSampleIdentity,
    pub contract_type: BasisContractType,
    pub period: ProviderBasisPeriod,
    pub period_start_us: UnixMicros,
    pub index_price: PriceQuotePerBase,
    pub futures_price: PriceQuotePerBase,
    pub absolute_basis: PriceQuotePerBase,
    pub basis_rate: Ratio,
    pub annualized_basis_rate: Option<Ratio>,
    pub admission: ReferenceAdmission,
    pub provider_period_revision: Option<u64>,
    pub record_kind: ProviderBasisRecordKind,
    pub is_new_value: bool,
    pub closed_at_confirmation: bool,
    pub limitations: LimitationSet,
}

/// One typed fact projected from an already accepted compatibility observation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ReferenceFact {
    SpotTrade(SpotTradePriceFact),
    PerpetualTrade(PerpetualTradePriceFact),
    Mark(MarkPriceFact),
    Index(IndexPriceFact),
    EstimatedSettlement(EstimatedSettlementPriceFact),
    CurrentFunding(CurrentFundingFact),
    FundingPolicy(FundingPolicyAdjustmentSample),
    ProviderBasis(ProviderBasisSample),
}

impl ReferenceFact {
    /// Exact provider identity inherited from the accepted input.
    #[must_use]
    pub const fn identity(&self) -> ProviderSampleIdentity {
        match self {
            Self::SpotTrade(value) => value.identity,
            Self::PerpetualTrade(value) => value.identity,
            Self::Mark(value) => value.identity,
            Self::Index(value) => value.identity,
            Self::EstimatedSettlement(value) => value.identity,
            Self::CurrentFunding(value) => value.identity,
            Self::FundingPolicy(value) => value.identity,
            Self::ProviderBasis(value) => value.identity,
        }
    }
}

/// Allocation-free projection of up to four facts from one accepted envelope.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReferenceFactBatch {
    items: [Option<ReferenceFact>; 4],
    len: u8,
}

provider_data_class!(
    MarkPriceFact,
    IndexPriceFact,
    EstimatedSettlementPriceFact,
    CurrentFundingFact,
    FundingPolicyAdjustmentSample,
    ProviderBasisSample,
);
