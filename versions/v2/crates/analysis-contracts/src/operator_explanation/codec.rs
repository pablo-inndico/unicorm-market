use super::*;
pub(super) mod unit {
    use super::MeasurementUnit;
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(value: &MeasurementUnit, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(value.code())
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<MeasurementUnit, D::Error> {
        let code = String::deserialize(d)?;
        MeasurementUnit::from_code(&code)
            .map_err(|_| serde::de::Error::custom("unknown measurement unit"))
    }
}
const REASONS: [InputReason; 27] = [
    InputReason::None,
    InputReason::UnsupportedSchema,
    InputReason::ForeignSettings,
    InputReason::WrongUnit,
    InputReason::WrongDefinition,
    InputReason::WrongScope,
    InputReason::WrongHorizon,
    InputReason::WrongSource,
    InputReason::MissingProvenance,
    InputReason::GenerationChanged,
    InputReason::OutOfOrder,
    InputReason::FutureInput,
    InputReason::Stale,
    InputReason::Warming,
    InputReason::InvalidBook,
    InputReason::IncompleteCoverage,
    InputReason::Discontinuous,
    InputReason::SourceLimited,
    InputReason::SkewExceeded,
    InputReason::MissingInput,
    InputReason::NonFinite,
    InputReason::OutOfRange,
    InputReason::Capacity,
    InputReason::WrongModel,
    InputReason::NotAdmitted,
    InputReason::InvalidRange,
    InputReason::MissingArtifact,
];
fn reason(code: &str) -> Result<InputReason, InputReason> {
    REASONS
        .into_iter()
        .find(|r| explanation_reason(*r).0 == code)
        .ok_or(InputReason::WrongDefinition)
}
fn rel(code: &str) -> Result<ThesisRelation, InputReason> {
    [
        ThesisRelation::Supporting,
        ThesisRelation::Conflicting,
        ThesisRelation::NonDirectional,
        ThesisRelation::Independent,
        ThesisRelation::Context,
        ThesisRelation::Unavailable,
    ]
    .into_iter()
    .find(|r| projection::relation(*r) == code)
    .ok_or(InputReason::WrongDefinition)
}
pub(super) fn validate(v: &ExplanationView) -> Result<(), InputReason> {
    if v.schema_version != 1
        || v.measurement_schema_version != v2_runtime_core::INTERNAL_MEASUREMENT_SCHEMA_VERSION
    {
        return Err(InputReason::UnsupportedSchema);
    }
    if v.pair.is_empty()
        || v.pair.len() > 64
        || v.horizon_us == 0
        || v.input_assessed_at_us > v.assessed_at_us
        || v.expires_at_us.is_some_and(|x| x < v.assessed_at_us)
    {
        return Err(InputReason::WrongScope);
    }
    let tr = reason(&v.thesis_reason)?;
    let or = reason(&v.opportunity_reason)?;
    let th = match v.agreement.as_deref() {
        Some("BID_HEAVY_WITH_BUYS" | "ASK_HEAVY_WITH_SELLS") => {
            explanation_relation(ThesisRelation::Supporting)
        }
        Some("CONFLICT") => explanation_relation(ThesisRelation::Conflicting),
        Some("NO_JOINT_DIRECTION") => explanation_relation(ThesisRelation::NonDirectional),
        Some("UNAVAILABLE") | None if tr != InputReason::None => explanation_reason(tr),
        _ => return Err(InputReason::WrongDefinition),
    };
    let op = if v.opportunity_state == "AVAILABLE" && or == InputReason::None {
        (
            "TERMINAL_RANGE_AVAILABLE",
            "Horizon-specific terminal quantiles are available; this is not execution approval.",
        )
    } else if v.opportunity_state == "UNAVAILABLE" && or != InputReason::None {
        explanation_reason(or)
    } else {
        return Err(InputReason::WrongDefinition);
    };
    if !["ADVISORY", "UNAVAILABLE"].contains(&v.thesis_state.as_str())
        || (v.thesis_code.as_str(), v.thesis_text.as_str()) != th
        || (v.opportunity_code.as_str(), v.opportunity_text.as_str()) != op
        || reason(&v.dominant_reason)? != if or != InputReason::None { or } else { tr }
    {
        return Err(InputReason::WrongDefinition);
    }
    let active = v.opportunity_state == "AVAILABLE";
    if active != v.model.is_some()
        || active != v.terminal_return_bits.is_some()
        || active != v.origin_at_us.is_some()
        || active != v.outcome_at_us.is_some()
        || active != v.opportunity_expires_at_us.is_some()
    {
        return Err(InputReason::WrongModel);
    }
    let fields = if let Some(m) = &v.model {
        let kind = match m.kind.as_str() {
            "B0" => BaselineModel::B0,
            "B1" => BaselineModel::B1,
            "C1" => BaselineModel::C1,
            _ => return Err(InputReason::WrongModel),
        };
        if m.version.is_empty()
            || m.version.len() > 128
            || m.feature_version != FeatureSchema::for_model(kind).version
            || m.instrument != v.pair
            || m.horizon_us != v.horizon_us
            || m.venue.is_empty()
            || m.venue.len() > 64
            || m.market_type.is_empty()
            || m.market_type.len() > 64
        {
            return Err(InputReason::WrongModel);
        }
        let origin = v.origin_at_us.unwrap();
        let expiry = v.opportunity_expires_at_us.unwrap();
        if origin > v.assessed_at_us
            || origin.checked_add(v.horizon_us) != v.outcome_at_us
            || v.outcome_at_us.unwrap() <= v.assessed_at_us
            || expiry < v.assessed_at_us
            || v.expires_at_us.is_none_or(|x| x > expiry)
        {
            return Err(InputReason::Stale);
        }
        kind.scalar_count()
    } else {
        0
    };
    if let Some(bits) = v.terminal_return_bits {
        let values = bits.map(f64::from_bits);
        if values.iter().any(|x| !x.is_finite()) {
            return Err(InputReason::NonFinite);
        }
        if values[1] > values[2] || values[2] > values[3] {
            return Err(InputReason::InvalidRange);
        }
    }
    for (k, row) in v.rows.iter().enumerate() {
        let r = reason(&row.reason)?;
        let rel = rel(&row.relation)?;
        super::coherence::row(v, row, k, r, rel)?;
        let c = BASELINE_METRICS[k].contract();
        let ns = if c.namespace == NativeNamespace::Context {
            "context"
        } else {
            "legacy_evidence"
        };
        if row.metric != k
            || row.namespace != ns
            || row.definition_version != c.definition_version
            || row.unit != c.unit
            || row.model_input != (k < fields)
        {
            return Err(InputReason::WrongDefinition);
        }
        let label = if r != InputReason::None {
            if rel != ThesisRelation::Unavailable || row.value_bits.is_some() {
                return Err(InputReason::WrongDefinition);
            }
            explanation_reason(r)
        } else if row.code == "MODEL_INPUT" && row.model_input && rel == ThesisRelation::Context {
            (
                "MODEL_INPUT",
                "This is an input of the referenced model, not a directional contribution.",
            )
        } else {
            if rel == ThesisRelation::Unavailable {
                return Err(InputReason::WrongDefinition);
            }
            explanation_relation(rel)
        };
        if (row.code.as_str(), row.text.as_str()) != label
            || (r == InputReason::None
                && (row.value_bits.is_none() || row.source.is_none() || row.scope.is_none()))
        {
            return Err(InputReason::WrongDefinition);
        }
        if row
            .value_bits
            .is_some_and(|b| !f64::from_bits(b).is_finite())
        {
            return Err(InputReason::NonFinite);
        }
        if let Some(s) = &row.source {
            let owner = match k {
                4 => "EXECUTED_FLOW",
                5 => "LIQUIDITY",
                _ => "CONTEXT",
            };
            if s.owner != owner
                || s.instrument != v.pair
                || s.route.is_empty()
                || s.route.len() > 256
                || s.generation == 0
                || s.sequence == 0
                || s.publication_revision == 0
                || s.event_at_us > s.calculated_at_us
                || s.received_at_us > s.calculated_at_us
                || s.calculated_at_us > s.published_at_us
                || s.published_at_us > v.assessed_at_us
            {
                return Err(InputReason::MissingProvenance);
            }
        }
        if let Some(s) = &row.scope {
            if s.temporal_coverage_bps > 10000 || s.sample_coverage_bps > 10000 {
                return Err(InputReason::WrongScope);
            }
            match (
                s.bid_levels,
                s.ask_levels,
                s.farthest_bid_bits,
                s.farthest_ask_bits,
            ) {
                (Some(b), Some(a), Some(bid), Some(ask))
                    if b > 0
                        && a > 0
                        && b <= 1000
                        && a <= 1000
                        && f64::from_bits(bid).is_finite()
                        && f64::from_bits(ask).is_finite()
                        && f64::from_bits(bid) > 0.
                        && f64::from_bits(ask) > f64::from_bits(bid) => {}
                (None, None, None, None) => {}
                _ => return Err(InputReason::WrongScope),
            }
        }
    }
    super::coherence::joint(v)?;
    Ok(())
}
pub fn encode_explanation(view: &ExplanationView) -> Result<Vec<u8>, InputReason> {
    validate(view)?;
    let bytes = serde_json::to_vec(view).map_err(|_| InputReason::WrongDefinition)?;
    if bytes.len() > EXPLANATION_WIRE_MAX_BYTES {
        return Err(InputReason::Capacity);
    }
    Ok(bytes)
}
pub fn decode_explanation(bytes: &[u8]) -> Result<ExplanationView, InputReason> {
    if bytes.len() > EXPLANATION_WIRE_MAX_BYTES {
        return Err(InputReason::Capacity);
    }
    let view = serde_json::from_slice(bytes).map_err(|_| InputReason::WrongDefinition)?;
    validate(&view)?;
    Ok(view)
}
