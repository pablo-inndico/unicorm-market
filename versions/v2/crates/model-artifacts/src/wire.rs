//! External JSON only; internal participants keep full Settings and native contracts.
use serde::{Deserialize, Serialize};
use v2_analysis_contracts::*;
use v2_runtime_core::{BasisPoints, DurationMicros, UnixMicros};
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Envelope {
    pub body: Body,
    pub content_sha256: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Body {
    pub schema_version: u16,
    pub measurement_schema_version: u32,
    pub target_unit: String,
    pub manifest_schema_version: u16,
    pub kind: String,
    pub label: String,
    pub feature_schema_version: u16,
    pub feature_measurement_schema_version: u32,
    pub feature_set_version: String,
    #[serde(deserialize_with = "crate::bounded::fields")]
    pub fields: Vec<Field>,
    pub instrument: String,
    pub venue: String,
    pub market_type: String,
    pub horizon_us: DurationMicros,
    pub fit_started_us: UnixMicros,
    pub fit_through_us: UnixMicros,
    pub calibration_started_us: UnixMicros,
    pub calibration_through_us: UnixMicros,
    pub dataset_id: String,
    pub fit_run_id: String,
    pub calibration_run_id: String,
    pub valid_from_us: UnixMicros,
    pub valid_until_us: UnixMicros,
    pub intercept_bps: BasisPoints,
    #[serde(deserialize_with = "crate::bounded::coefficients")]
    pub coefficients: Vec<ModelCoefficient>,
    #[serde(deserialize_with = "crate::bounded::residuals")]
    pub ordered_residuals_bps: Vec<BasisPoints>,
    pub minimum_calibration_samples: usize,
    pub calibrated_fit: String,
}
#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Field {
    id: String,
    namespace: String,
    definition: String,
    unit: String,
    meaning: String,
}
impl From<&NativeMetricContract> for Field {
    fn from(f: &NativeMetricContract) -> Self {
        Self {
            id: format!("{:?}", f.id),
            namespace: format!("{:?}", f.namespace),
            definition: f.definition_version.into(),
            unit: f.unit.code().into(),
            meaning: format!("{:?}", f.meaning),
        }
    }
}
impl Body {
    pub fn from_native(a: &BaselineArtifact) -> Self {
        let m = &a.manifest;
        let id = &m.identity;
        let f = &id.features;
        Self {
            schema_version: a.schema_version,
            measurement_schema_version: a.measurement_schema_version,
            target_unit: a.target_unit.code().into(),
            manifest_schema_version: m.schema_version,
            kind: format!("{:?}", id.kind),
            label: id.version.clone(),
            feature_schema_version: f.schema_version,
            feature_measurement_schema_version: f.measurement_schema_version,
            feature_set_version: f.version.clone(),
            fields: f.fields.iter().map(Field::from).collect(),
            instrument: id.instrument.clone(),
            venue: format!("{:?}", id.venue),
            market_type: format!("{:?}", id.market_type),
            horizon_us: id.horizon_us,
            fit_started_us: a.fit_started_us,
            fit_through_us: m.fit_through_us,
            calibration_started_us: a.calibration_started_us,
            calibration_through_us: m.calibration_through_us,
            dataset_id: a.dataset_id.clone(),
            fit_run_id: a.fit_run_id.clone(),
            calibration_run_id: a.calibration_run_id.clone(),
            valid_from_us: a.valid_from_us,
            valid_until_us: a.valid_until_us,
            intercept_bps: a.intercept_bps,
            coefficients: a.coefficients.clone(),
            ordered_residuals_bps: a.ordered_residuals_bps.clone(),
            minimum_calibration_samples: a.minimum_calibration_samples,
            calibrated_fit: a.calibrated_fit.hex(),
        }
    }
    pub fn into_native(self) -> Result<BaselineArtifact, ArtifactError> {
        use v2_runtime_core::{
            INTERNAL_MEASUREMENT_SCHEMA_VERSION, MarketType, MeasurementUnit, Venue,
        };
        if self.schema_version != 1
            || self.measurement_schema_version != INTERNAL_MEASUREMENT_SCHEMA_VERSION
            || self.feature_schema_version != 1
            || self.feature_measurement_schema_version != INTERNAL_MEASUREMENT_SCHEMA_VERSION
        {
            return Err(InputReason::UnsupportedSchema.into());
        }
        if self.target_unit != MeasurementUnit::BasisPoints.code() {
            return Err(InputReason::WrongUnit.into());
        }
        let kind = match self.kind.as_str() {
            "B0" => BaselineModel::B0,
            "B1" => BaselineModel::B1,
            "C1" => BaselineModel::C1,
            _ => return Err(InputReason::WrongModel.into()),
        };
        let schema = FeatureSchema::for_model(kind);
        if self.feature_set_version != schema.version || self.fields.len() != schema.fields.len() {
            return Err(InputReason::WrongDefinition.into());
        }
        for (f, expected) in self.fields.iter().zip(&schema.fields) {
            let e = Field::from(expected);
            if f.unit != e.unit {
                return Err(InputReason::WrongUnit.into());
            }
            if *f != e {
                return Err(InputReason::WrongDefinition.into());
            }
        }
        if self.venue != "BinanceFutures" || self.market_type != "UsdtMarginedPerpetual" {
            return Err(InputReason::WrongSource.into());
        }
        Ok(BaselineArtifact {
            schema_version: self.schema_version,
            measurement_schema_version: self.measurement_schema_version,
            target_unit: MeasurementUnit::BasisPoints,
            manifest: ModelManifest {
                schema_version: self.manifest_schema_version,
                identity: ModelIdentity {
                    kind,
                    version: self.label,
                    features: schema,
                    instrument: self.instrument,
                    venue: Venue::BinanceFutures,
                    market_type: MarketType::UsdtMarginedPerpetual,
                    horizon_us: self.horizon_us,
                },
                fit_through_us: self.fit_through_us,
                calibration_through_us: self.calibration_through_us,
                admission: None,
            },
            fit_started_us: self.fit_started_us,
            calibration_started_us: self.calibration_started_us,
            dataset_id: self.dataset_id,
            fit_run_id: self.fit_run_id,
            calibration_run_id: self.calibration_run_id,
            valid_from_us: self.valid_from_us,
            valid_until_us: self.valid_until_us,
            intercept_bps: self.intercept_bps,
            coefficients: self.coefficients,
            ordered_residuals_bps: self.ordered_residuals_bps,
            minimum_calibration_samples: self.minimum_calibration_samples,
            calibrated_fit: ArtifactDigest::from_hex(&self.calibrated_fit)
                .ok_or(ArtifactError::Malformed)?,
        })
    }
}
