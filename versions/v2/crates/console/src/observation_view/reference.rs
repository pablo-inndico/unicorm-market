mod parse;
mod quality;
mod quality_rows;
mod rows;

use v2_market_observation::{LimitationCode, MarketFamily, SourceRoute};

use super::model::{
    ObservationFamilyRow, ReferenceDirectKind, ReferenceIdentityRow, ReferenceProviderKind,
    ReferenceView,
};

pub(super) fn parse(
    section: &str,
    expected_revision: u64,
    expected_fingerprint: u64,
) -> Result<ReferenceView, String> {
    parse::parse(section, expected_revision, expected_fingerprint)
}

pub(super) fn lines(
    width: u16,
    view: &ReferenceView,
    families: &[ObservationFamilyRow],
) -> Vec<ratatui::text::Line<'static>> {
    rows::lines(width, view, families)
}

fn limitations(value: &str) -> Result<Vec<LimitationCode>, String> {
    if value == "-" {
        return Ok(Vec::new());
    }
    value
        .split('.')
        .map(|code| {
            LimitationCode::from_code(code.parse().map_err(|_| "invalid reference limitation")?)
                .map_err(|_| "unknown reference limitation".to_owned())
        })
        .collect()
}

pub(super) fn limitation_name(value: LimitationCode) -> &'static str {
    match value {
        LimitationCode::PayloadIdentityMissing => "Payload identity missing",
        LimitationCode::PartialProviderCoverage => "Partial provider coverage",
        LimitationCode::MissingNonRpiQuantity => "Missing non-RPI quantity",
        LimitationCode::CredentialUnavailable => "Credential unavailable",
        LimitationCode::RateLimited => "Rate limited",
        LimitationCode::StaleInput => "Stale input",
        LimitationCode::ExcessiveJoinSkew => "Excessive join skew",
        LimitationCode::SequenceGap => "Sequence gap",
        LimitationCode::AdmissionLoss => "Admission loss",
        LimitationCode::RecorderLoss => "Recorder loss",
        LimitationCode::UnsupportedRoute => "Unsupported route",
        LimitationCode::InvalidProviderValue => "Invalid provider value",
        LimitationCode::ZeroDenominator => "Zero denominator",
        LimitationCode::ReducerCapacityLoss => "Reducer capacity loss",
        LimitationCode::ArithmeticOverflow => "Arithmetic overflow",
        LimitationCode::ProviderAggregatedExecution => "Provider aggregated execution",
        LimitationCode::ProviderNotReported => "Provider not reported",
        LimitationCode::ProvisionalProviderPeriod => "Provisional provider period",
        LimitationCode::ProviderPeriodOutsideRetention => "Provider period outside retention",
        LimitationCode::NotComparablePeriod => "Not comparable period",
        LimitationCode::SourceUnavailable => "Source unavailable",
        LimitationCode::SourceStartFailed => "Source start failed",
        LimitationCode::SourceSaturated => "Source saturated",
        LimitationCode::ProviderUnitNotExplicit => "Provider unit not explicit",
        LimitationCode::DatasetOnly => "Dataset only",
        LimitationCode::LateArrival => "Late arrival",
        LimitationCode::RecordingDisabled => "Recording disabled",
        LimitationCode::BaseCaptureUnavailable => "Base capture unavailable",
        LimitationCode::RecorderSaturated => "Recorder saturated",
        LimitationCode::MissingReferencePrice => "Missing reference price",
        LimitationCode::LateSample => "Late sample",
    }
}

fn availability(code: u8) -> Result<&'static str, String> {
    match code {
        1 => Ok("WARMING"),
        2 => Ok("AUTHORITATIVE"),
        3 => Ok("PARTIAL"),
        4 => Ok("STALE"),
        5 => Ok("UNAVAILABLE"),
        _ => Err("unknown reference availability".to_owned()),
    }
}

fn coverage(
    present: bool,
    retained: usize,
    complete: usize,
) -> Result<Option<(usize, usize)>, String> {
    if complete > retained || (!present && (retained != 0 || complete != 0)) {
        return Err("invalid reference coverage".to_owned());
    }
    Ok(present.then_some((retained, complete)))
}

fn coherent_pair(view: &ReferenceView) -> bool {
    let mut pairs = view
        .direct
        .iter()
        .filter_map(|row| row.identity.as_ref().map(|identity| identity.pair.as_str()))
        .chain(
            view.provider
                .iter()
                .filter_map(|row| row.identity.as_ref().map(|identity| identity.pair.as_str())),
        )
        .chain(
            view.quality
                .iter()
                .filter_map(|row| row.identity.as_ref().map(|identity| identity.pair.as_str())),
        );
    pairs
        .next()
        .is_none_or(|expected| pairs.all(|pair| pair == expected))
}

fn finite(bits: Option<u64>) -> Result<(), String> {
    if bits.is_some_and(|bits| !f64::from_bits(bits).is_finite()) {
        Err("non-finite reference scalar".to_owned())
    } else {
        Ok(())
    }
}

fn decode_section(value: &str) -> Result<Vec<u8>, String> {
    let parts = value.split(',').collect::<Vec<_>>();
    if parts.len() != 3 || parts[0] != "ref1" {
        return Err("invalid reference section".to_owned());
    }
    let length = parts[1]
        .parse::<usize>()
        .map_err(|_| "invalid reference length")?;
    if parts[2].len() != length.saturating_mul(2) || parts[2].len() % 2 != 0 {
        return Err("reference length mismatch".to_owned());
    }
    parts[2]
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            if !pair
                .iter()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(byte))
            {
                return Err("invalid reference hexadecimal".to_owned());
            }
            u8::from_str_radix(std::str::from_utf8(pair).unwrap_or_default(), 16)
                .map_err(|_| "invalid reference hexadecimal".to_owned())
        })
        .collect()
}

fn flag(fields: &[&str], index: usize) -> Result<bool, String> {
    match fields.get(index).copied() {
        Some("0") => Ok(false),
        Some("1") => Ok(true),
        _ => Err("invalid reference flag".to_owned()),
    }
}

fn number<T: std::str::FromStr>(fields: &[&str], index: usize) -> Result<T, String> {
    fields
        .get(index)
        .ok_or("missing reference field")?
        .parse()
        .map_err(|_| "invalid reference number".to_owned())
}

fn validate_route(
    kind: ReferenceDirectKind,
    id: Option<&ReferenceIdentityRow>,
) -> Result<(), String> {
    let expected = match kind {
        ReferenceDirectKind::SpotTrade => (MarketFamily::Spot, SourceRoute::SpotPublicTrade),
        ReferenceDirectKind::PerpetualTrade => {
            (MarketFamily::UsdM, SourceRoute::FuturesPublicTrade)
        }
    };
    if id.is_some_and(|id| (id.market_family, id.route) != expected) {
        Err("direct reference route mismatch".to_owned())
    } else {
        Ok(())
    }
}

fn validate_provider(
    kind: ReferenceProviderKind,
    present: bool,
    values: &[Option<u64>; 5],
    id: Option<&ReferenceIdentityRow>,
) -> Result<(), String> {
    let required = match kind {
        ReferenceProviderKind::MarkPrice
        | ReferenceProviderKind::IndexPrice
        | ReferenceProviderKind::EstimatedSettlement => values[0].is_some(),
        ReferenceProviderKind::CurrentFunding => values[0].is_some(),
        ReferenceProviderKind::FundingPolicy => values[0].is_some() && values[1].is_some(),
        ReferenceProviderKind::ProviderBasis => values[..4].iter().all(Option::is_some),
    };
    if present && !required {
        return Err("provider reference value missing".to_owned());
    }
    let route = match kind {
        ReferenceProviderKind::MarkPrice
        | ReferenceProviderKind::IndexPrice
        | ReferenceProviderKind::EstimatedSettlement
        | ReferenceProviderKind::CurrentFunding => SourceRoute::MarkPrice,
        ReferenceProviderKind::FundingPolicy => SourceRoute::FundingPolicy,
        ReferenceProviderKind::ProviderBasis => SourceRoute::ProviderBasis,
    };
    if id.is_some_and(|id| id.market_family != MarketFamily::UsdM || id.route != route) {
        Err("provider reference route mismatch".to_owned())
    } else {
        Ok(())
    }
}
