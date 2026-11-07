use v2_runtime_core::{MeasurementUnit, UnixMicros};

use crate::{IdentityError, LimitationCode};

/// Finite scalar whose exact measurement semantics are carried by `MetricIdentity`.
pub type MetricScalar = f64;

macro_rules! metric_code_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $code:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub enum $name { $($variant),+ }

        impl $name {
            pub const ALL: [Self; metric_code_enum!(@count $($variant),+)] = [$(Self::$variant),+];
            #[must_use]
            pub const fn code(self) -> u16 { match self { $(Self::$variant => $code),+ } }
            pub const fn from_code(code: u16) -> Result<Self, IdentityError> {
                match code { $($code => Ok(Self::$variant),)+ _ => Err(IdentityError::UnknownCode) }
            }
        }
    };
    (@count $($item:ident),+) => { <[()]>::len(&[$(metric_code_enum!(@unit $item)),+]) };
    (@unit $item:ident) => { () };
}

metric_code_enum! {
    /// Closed descriptive metric vocabulary.
    MetricId {
        RpiExecutedShare = 1,
        SpotPerpetualBasis = 2,
        MarkIndexPremium = 3,
        OpenInterestChange = 4,
        LiquidationIntensity = 5,
        GlobalAccountRatioChange = 6,
        TopTraderAccountRatioChange = 7,
        TopTraderPositionRatioChange = 8,
        RpiExecutedQuantity = 9,
        ProviderBasisReconciliation = 10,
        OpenInterestMarkedQuoteAmount = 11,
    }
}

metric_code_enum! {
    /// Versioned formula identity; changing semantics requires a new value.
    FormulaId {
        RpiExecutedShareV1 = 1,
        SpotPerpetualBasisV1 = 2,
        MarkIndexPremiumV1 = 3,
        OpenInterestChangeV1 = 4,
        LiquidationIntensityV1 = 5,
        RatioChangeV1 = 6,
        RpiExecutedQuantityV1 = 7,
        ProviderBasisReconciliationV1 = 8,
        OpenInterestMarkedQuoteAmountV1 = 9,
        RpiExecutedShareV2 = 10,
        RpiExecutedQuantityV2 = 11,
    }
}

/// Complete metric semantics carried with values and replay records.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MetricIdentity {
    pub metric: MetricId,
    pub formula: FormulaId,
    pub unit: MeasurementUnit,
    pub window_us: u64,
}

impl MetricIdentity {
    pub const fn new(
        metric: MetricId,
        formula: FormulaId,
        unit: MeasurementUnit,
        window_us: u64,
    ) -> Result<Self, IdentityError> {
        if window_us == 0 {
            return Err(IdentityError::ZeroWindow);
        }
        Ok(Self {
            metric,
            formula,
            unit,
            window_us,
        })
    }
}

/// One finite metric value with its exact formula and limitations.
#[derive(Clone, Debug, PartialEq)]
pub struct MetricValue {
    pub identity: MetricIdentity,
    pub value: MetricScalar,
    pub observed_at_us: UnixMicros,
    pub limitations: Box<[LimitationCode]>,
}

impl MetricValue {
    #[must_use]
    pub fn new(
        identity: MetricIdentity,
        value: MetricScalar,
        observed_at_us: UnixMicros,
        limitations: impl IntoIterator<Item = LimitationCode>,
    ) -> Option<Self> {
        value.is_finite().then(|| Self {
            identity,
            value,
            observed_at_us,
            limitations: limitations.into_iter().collect(),
        })
    }
}
