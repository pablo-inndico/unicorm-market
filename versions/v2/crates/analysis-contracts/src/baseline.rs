//! Closed first-experiment schema: native meanings, never an indicator registry.
use v2_runtime_core::{MeasurementUnit, SharedSettingsSnapshot};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InputReason {
    None,
    UnsupportedSchema,
    ForeignSettings,
    WrongUnit,
    WrongDefinition,
    WrongScope,
    WrongHorizon,
    WrongSource,
    MissingProvenance,
    GenerationChanged,
    OutOfOrder,
    FutureInput,
    Stale,
    Warming,
    InvalidBook,
    IncompleteCoverage,
    Discontinuous,
    SourceLimited,
    SkewExceeded,
    MissingInput,
    NonFinite,
    OutOfRange,
    Capacity,
    WrongModel,
    NotAdmitted,
    InvalidRange,
    MissingArtifact,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BaselineModel {
    B0,
    B1,
    C1,
}
impl BaselineModel {
    pub fn scalar_count(self) -> usize {
        match self {
            Self::B0 => 0,
            Self::B1 => 4,
            Self::C1 => 6,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(usize)]
pub enum BaselineMetric {
    Spread,
    DepthImbalance,
    FastVolatility,
    SlowVolatility,
    ExecutedImbalance,
    LiquidityPairChange,
}
pub const BASELINE_METRICS: [BaselineMetric; 6] = [
    BaselineMetric::Spread,
    BaselineMetric::DepthImbalance,
    BaselineMetric::FastVolatility,
    BaselineMetric::SlowVolatility,
    BaselineMetric::ExecutedImbalance,
    BaselineMetric::LiquidityPairChange,
];
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeNamespace {
    Context,
    LegacyEvidence,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeMeaning {
    LatestRepresentedBook,
    FastReturnWindow,
    SlowReturnWindow,
    RetainedEventWindow,
    LatestBookPair,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeMetricContract {
    pub id: BaselineMetric,
    pub namespace: NativeNamespace,
    pub definition_version: &'static str,
    pub unit: MeasurementUnit,
    pub meaning: NativeMeaning,
}
impl BaselineMetric {
    pub fn contract(self) -> NativeMetricContract {
        let (namespace, definition_version, unit, meaning) = match self {
            Self::Spread => (
                NativeNamespace::Context,
                "context-policy-v1",
                MeasurementUnit::BasisPoints,
                NativeMeaning::LatestRepresentedBook,
            ),
            Self::DepthImbalance => (
                NativeNamespace::Context,
                "context-policy-v1",
                MeasurementUnit::Ratio,
                NativeMeaning::LatestRepresentedBook,
            ),
            Self::FastVolatility => (
                NativeNamespace::Context,
                "context-policy-v1",
                MeasurementUnit::BasisPoints,
                NativeMeaning::FastReturnWindow,
            ),
            Self::SlowVolatility => (
                NativeNamespace::Context,
                "context-policy-v1",
                MeasurementUnit::BasisPoints,
                NativeMeaning::SlowReturnWindow,
            ),
            Self::ExecutedImbalance => (
                NativeNamespace::LegacyEvidence,
                "executed-flow-v1",
                MeasurementUnit::Ratio,
                NativeMeaning::RetainedEventWindow,
            ),
            Self::LiquidityPairChange => (
                NativeNamespace::LegacyEvidence,
                "liquidity-dynamics-v1",
                MeasurementUnit::QuoteAmount,
                NativeMeaning::LatestBookPair,
            ),
        };
        NativeMetricContract {
            id: self,
            namespace,
            definition_version,
            unit,
            meaning,
        }
    }
}
/// Fields are immutable model-manifest authority. All fields of a model are required.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FeatureSchema {
    pub schema_version: u16,
    pub measurement_schema_version: u32,
    pub model: BaselineModel,
    pub version: String,
    pub fields: Vec<NativeMetricContract>,
}
impl FeatureSchema {
    pub fn b0() -> Self {
        Self::for_model(BaselineModel::B0)
    }
    pub fn b1() -> Self {
        Self::for_model(BaselineModel::B1)
    }
    pub fn c1() -> Self {
        Self::for_model(BaselineModel::C1)
    }
    pub fn for_model(model: BaselineModel) -> Self {
        Self {
            schema_version: 1,
            measurement_schema_version: v2_runtime_core::INTERNAL_MEASUREMENT_SCHEMA_VERSION,
            model,
            version: match model {
                BaselineModel::B0 => "baseline-b0-v1",
                BaselineModel::B1 => "baseline-b1-v1",
                BaselineModel::C1 => "baseline-c1-v1",
            }
            .into(),
            fields: BASELINE_METRICS[..model.scalar_count()]
                .iter()
                .map(|x| x.contract())
                .collect(),
        }
    }
    pub fn validate(&self, _settings: &SharedSettingsSnapshot) -> Result<(), InputReason> {
        if self.schema_version != 1
            || self.measurement_schema_version
                != v2_runtime_core::INTERNAL_MEASUREMENT_SCHEMA_VERSION
        {
            return Err(InputReason::UnsupportedSchema);
        }
        let expected = Self::for_model(self.model);
        if self.version != expected.version || self.fields.len() != expected.fields.len() {
            return Err(InputReason::WrongDefinition);
        }
        for (got, want) in self.fields.iter().zip(expected.fields) {
            if got.id != want.id {
                return Err(InputReason::WrongDefinition);
            }
            if got.unit != want.unit {
                return Err(InputReason::WrongUnit);
            }
            if got.meaning != want.meaning {
                return Err(InputReason::WrongScope);
            }
            if *got != want {
                return Err(InputReason::WrongDefinition);
            }
        }
        Ok(())
    }
}

/// Explicit supported legacy evidence schema; unknown future versions fail closed.
pub const BASELINE_NATIVE_EVIDENCE_SCHEMA_VERSION: u32 = 1;
