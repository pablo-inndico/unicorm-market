use crate::{
    EvidenceAuthority, EvidenceFamily, EvidenceFamilySnapshot, EvidenceLifecycle, EvidenceMetric,
    EvidenceSnapshot, MeasurementUnit,
};

pub(crate) fn encode_evidence(value: &EvidenceSnapshot) -> String {
    let families = [
        &value.executed_flow,
        &value.liquidity,
        &value.derivatives,
        &value.forced_flow,
        &value.spot_perpetual,
        &value.volatility_activity,
    ]
    .into_iter()
    .map(encode_family)
    .collect::<Vec<_>>()
    .join("#");
    format!(
        "{}^{}^{}^{}^{}^{}^{}^{}",
        value.schema_version,
        clean(&value.evidence_set_version),
        value.revision,
        value.generated_at_us,
        value.source_revision,
        value.source_fingerprint,
        families,
        value.measurement_schema_version,
    )
}

pub(crate) fn decode_evidence(value: &str) -> Result<EvidenceSnapshot, String> {
    let fields = value.split('^').collect::<Vec<_>>();
    if fields.len() != 7 && fields.len() != 8 {
        return Err("invalid evidence snapshot".to_owned());
    }
    let families = fields[6]
        .split('#')
        .map(decode_family)
        .collect::<Result<Vec<_>, _>>()?;
    if families.len() != 6 {
        return Err("invalid evidence families".to_owned());
    }
    Ok(EvidenceSnapshot {
        schema_version: number(fields[0])? as u32,
        measurement_schema_version: if fields.len() == 8 {
            number(fields[7])? as u32
        } else {
            0
        },
        evidence_set_version: fields[1].to_owned(),
        revision: number(fields[2])?,
        generated_at_us: number(fields[3])?,
        source_revision: number(fields[4])?,
        source_fingerprint: number(fields[5])?,
        executed_flow: families[0].clone(),
        liquidity: families[1].clone(),
        derivatives: families[2].clone(),
        forced_flow: families[3].clone(),
        spot_perpetual: families[4].clone(),
        volatility_activity: families[5].clone(),
    })
}

fn encode_family(value: &EvidenceFamilySnapshot) -> String {
    let metrics = value
        .metrics
        .iter()
        .map(|metric| {
            format!(
                "{}:{}:{}",
                clean(&metric.name),
                metric
                    .value
                    .map_or_else(String::new, |value| value.to_string()),
                metric.unit.code(),
            )
        })
        .collect::<Vec<_>>()
        .join("~");
    [
        family_code(value.family).to_owned(),
        lifecycle_code(value.lifecycle).to_owned(),
        authority_code(value.authority).to_owned(),
        clean(&value.source),
        value.event_time_us.to_string(),
        value.receive_time_us.to_string(),
        value.freshness_us.to_string(),
        value.coverage_bps.to_string(),
        clean(&value.limitation),
        clean(&value.definition_version),
        value.quality.schema_version.to_string(),
        value.quality.freshness_us.to_string(),
        value.quality.observation_span_us.to_string(),
        value.quality.temporal_coverage_bps.to_string(),
        value.quality.sample_coverage_bps.to_string(),
        value.quality.rank_coverage_bps.to_string(),
        u8::from(value.quality.sequence_continuous).to_string(),
        value
            .quality
            .cross_source_skew_us
            .map_or_else(String::new, |value| value.to_string()),
        u8::from(value.quality.warmup_complete).to_string(),
        u8::from(value.quality.source_limited).to_string(),
        value.quality.loss_count.to_string(),
        metrics,
    ]
    .join(",")
}

fn decode_family(value: &str) -> Result<EvidenceFamilySnapshot, String> {
    let fields = value.splitn(22, ',').collect::<Vec<_>>();
    if fields.len() != 11 && fields.len() != 22 {
        return Err("invalid evidence family".to_owned());
    }
    let metrics_index = if fields.len() == 22 { 21 } else { 10 };
    let metrics = if fields[metrics_index].is_empty() {
        Vec::new()
    } else {
        fields[metrics_index]
            .split('~')
            .map(|value| {
                let parts = value.splitn(3, ':').collect::<Vec<_>>();
                if parts.len() != 3 {
                    return Err("invalid evidence metric".to_owned());
                }
                Ok(EvidenceMetric {
                    name: parts[0].to_owned(),
                    value: if parts[1].is_empty() {
                        None
                    } else {
                        Some(
                            parts[1]
                                .parse()
                                .map_err(|_| "invalid metric value".to_owned())?,
                        )
                    },
                    unit: MeasurementUnit::from_code(parts[2])
                        .map_err(|_| "invalid measurement unit".to_owned())?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?
    };
    let quality = if fields.len() == 22 {
        crate::EvidenceQuality {
            schema_version: number(fields[10])? as u16,
            freshness_us: number(fields[11])?,
            observation_span_us: number(fields[12])?,
            temporal_coverage_bps: number(fields[13])?,
            sample_coverage_bps: number(fields[14])?,
            rank_coverage_bps: number(fields[15])?,
            sequence_continuous: boolean(fields[16])?,
            cross_source_skew_us: if fields[17].is_empty() {
                None
            } else {
                Some(number(fields[17])?)
            },
            warmup_complete: boolean(fields[18])?,
            source_limited: boolean(fields[19])?,
            loss_count: number(fields[20])?,
        }
    } else {
        crate::EvidenceQuality {
            freshness_us: number(fields[6])?,
            temporal_coverage_bps: number(fields[7])?,
            sample_coverage_bps: number(fields[7])?,
            rank_coverage_bps: number(fields[7])?,
            sequence_continuous: true,
            warmup_complete: parse_authority(fields[2])? == EvidenceAuthority::Authoritative,
            ..crate::EvidenceQuality::default()
        }
    };
    Ok(EvidenceFamilySnapshot {
        family: parse_family(fields[0])?,
        lifecycle: parse_lifecycle(fields[1])?,
        authority: parse_authority(fields[2])?,
        source: fields[3].to_owned(),
        event_time_us: number(fields[4])?,
        receive_time_us: number(fields[5])?,
        freshness_us: number(fields[6])?,
        coverage_bps: number(fields[7])?,
        limitation: fields[8].to_owned(),
        definition_version: fields[9].to_owned(),
        quality,
        metrics,
    })
}

fn family_code(value: EvidenceFamily) -> &'static str {
    match value {
        EvidenceFamily::ExecutedFlow => "flow",
        EvidenceFamily::LiquidityDynamics => "liquidity",
        EvidenceFamily::DerivativesPressure => "derivatives",
        EvidenceFamily::ForcedFlow => "forced",
        EvidenceFamily::SpotPerpetual => "cross",
        EvidenceFamily::VolatilityActivity => "context",
    }
}
fn parse_family(value: &str) -> Result<EvidenceFamily, String> {
    match value {
        "flow" => Ok(EvidenceFamily::ExecutedFlow),
        "liquidity" => Ok(EvidenceFamily::LiquidityDynamics),
        "derivatives" => Ok(EvidenceFamily::DerivativesPressure),
        "forced" => Ok(EvidenceFamily::ForcedFlow),
        "cross" => Ok(EvidenceFamily::SpotPerpetual),
        "context" => Ok(EvidenceFamily::VolatilityActivity),
        _ => Err("invalid evidence family code".to_owned()),
    }
}
fn lifecycle_code(value: EvidenceLifecycle) -> &'static str {
    match value {
        EvidenceLifecycle::Proposed => "proposed",
        EvidenceLifecycle::Collected => "collected",
        EvidenceLifecycle::QualityVerified => "quality",
        EvidenceLifecycle::ValidatedForResearch => "validated",
        EvidenceLifecycle::RejectedRedundant => "rejected",
    }
}
fn parse_lifecycle(value: &str) -> Result<EvidenceLifecycle, String> {
    match value {
        "proposed" => Ok(EvidenceLifecycle::Proposed),
        "collected" => Ok(EvidenceLifecycle::Collected),
        "quality" => Ok(EvidenceLifecycle::QualityVerified),
        "validated" => Ok(EvidenceLifecycle::ValidatedForResearch),
        "rejected" => Ok(EvidenceLifecycle::RejectedRedundant),
        _ => Err("invalid evidence lifecycle".to_owned()),
    }
}
fn authority_code(value: EvidenceAuthority) -> &'static str {
    match value {
        EvidenceAuthority::Authoritative => "authoritative",
        EvidenceAuthority::Warming => "warming",
        EvidenceAuthority::Partial => "partial",
        EvidenceAuthority::Stale => "stale",
        EvidenceAuthority::Disagreement => "disagreement",
        EvidenceAuthority::Unavailable => "unavailable",
    }
}
fn parse_authority(value: &str) -> Result<EvidenceAuthority, String> {
    match value {
        "authoritative" => Ok(EvidenceAuthority::Authoritative),
        "warming" => Ok(EvidenceAuthority::Warming),
        "partial" => Ok(EvidenceAuthority::Partial),
        "stale" => Ok(EvidenceAuthority::Stale),
        "disagreement" => Ok(EvidenceAuthority::Disagreement),
        "unavailable" => Ok(EvidenceAuthority::Unavailable),
        _ => Err("invalid evidence authority".to_owned()),
    }
}

fn clean(value: &str) -> String {
    value.replace(['^', '#', '~', ',', ':', '|'], "/")
}
fn number(value: &str) -> Result<u64, String> {
    value
        .parse()
        .map_err(|_| "invalid evidence number".to_owned())
}
fn boolean(value: &str) -> Result<bool, String> {
    match value {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err("invalid evidence boolean".to_owned()),
    }
}
