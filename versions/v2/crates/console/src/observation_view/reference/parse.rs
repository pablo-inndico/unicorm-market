use v2_market_observation::{
    DataClass, FormulaId, IdentityProvenance, MarketFamily, MetricId, PairIdentity, SourceRoute,
    TradeSide, VenueId,
};
use v2_runtime_core::MeasurementUnit;

use super::{
    availability, coherent_pair, coverage, decode_section, finite, flag, limitations, number,
    validate_provider, validate_route,
};
use crate::observation_view::model::{
    ReferenceDirectKind, ReferenceDirectRow, ReferenceIdentityRow, ReferenceMetricRow,
    ReferenceProviderKind, ReferenceProviderRow, ReferenceView,
};

pub(super) fn parse(
    section: &str,
    expected_revision: u64,
    expected_fingerprint: u64,
) -> Result<ReferenceView, String> {
    let body = decode_section(section)?;
    let text = std::str::from_utf8(&body).map_err(|_| "reference payload is not UTF-8")?;
    let mut rows = text.split(';');
    let header = rows
        .next()
        .ok_or("missing reference header")?
        .split(',')
        .collect::<Vec<_>>();
    if header.len() != 4 || header[0] != "1" {
        return Err("unsupported reference section schema".to_owned());
    }
    let mut view = ReferenceView {
        schema_version: number(&header, 0)?,
        settings_revision: number(&header, 1)?,
        settings_fingerprint: number(&header, 2)?,
        published_at_us: number(&header, 3)?,
        direct: Vec::with_capacity(2),
        provider: Vec::with_capacity(6),
        metrics: Vec::with_capacity(3),
        quality: Vec::with_capacity(2),
    };
    if (view.settings_revision, view.settings_fingerprint)
        != (expected_revision, expected_fingerprint)
    {
        return Err("reference Settings identity mismatch".to_owned());
    }
    for row in rows {
        match row.split(',').next() {
            Some("d") => view.direct.push(parse_direct(row, &view)?),
            Some("p") => view.provider.push(parse_provider(row, &view)?),
            Some("m") => view.metrics.push(parse_metric(row)?),
            Some("q") => view.quality.push(super::quality::parse(row, &view)?),
            _ => return Err("unknown reference row".to_owned()),
        }
    }
    if !complete(&view) || !coherent_pair(&view) {
        return Err("incomplete or duplicate reference rows".to_owned());
    }
    Ok(view)
}

fn parse_direct(value: &str, view: &ReferenceView) -> Result<ReferenceDirectRow, String> {
    let f = value.split(',').collect::<Vec<_>>();
    if f.len() != 24
        || number::<u8>(&f, 2)? != 1
        || number::<u16>(&f, 3)? != DataClass::DirectMarketEvent.code()
    {
        return Err("invalid direct reference row".to_owned());
    }
    let kind = match number::<u8>(&f, 1)? {
        1 => ReferenceDirectKind::SpotTrade,
        2 => ReferenceDirectKind::PerpetualTrade,
        _ => return Err("unknown direct reference kind".to_owned()),
    };
    let present = flag(&f, 4)?;
    let identity = parse_identity(&f, 15, present, view)?;
    if !present && [5, 6, 7, 8].into_iter().any(|index| f[index] != "0") {
        return Err("absent direct row carries value".to_owned());
    }
    let price_bits = present.then(|| number(&f, 5)).transpose()?;
    let quantity_bits = present.then(|| number(&f, 6)).transpose()?;
    finite(price_bits)?;
    finite(quantity_bits)?;
    let side = match (present, number::<u8>(&f, 7)?) {
        (true, 1) => Some(TradeSide::Buy),
        (true, 2) => Some(TradeSide::Sell),
        (false, 0) => None,
        _ => return Err("invalid direct side".to_owned()),
    };
    validate_route(kind, identity.as_ref())?;
    Ok(ReferenceDirectRow {
        kind,
        price_bits,
        quantity_bits,
        side,
        age_us: number(&f, 8)?,
        cadence_us: number(&f, 9)?,
        availability: availability(number(&f, 10)?)?,
        coverage: coverage(flag(&f, 11)?, number(&f, 12)?, number(&f, 13)?)?,
        limitations: limitations(f[14])?,
        identity,
    })
}

fn parse_provider(value: &str, view: &ReferenceView) -> Result<ReferenceProviderRow, String> {
    let f = value.split(',').collect::<Vec<_>>();
    if f.len() != 33
        || number::<u8>(&f, 2)? != 1
        || number::<u16>(&f, 3)? != DataClass::ProviderAggregateSample.code()
    {
        return Err("invalid provider reference row".to_owned());
    }
    let kind = match number::<u8>(&f, 1)? {
        1 => ReferenceProviderKind::MarkPrice,
        2 => ReferenceProviderKind::IndexPrice,
        3 => ReferenceProviderKind::EstimatedSettlement,
        4 => ReferenceProviderKind::CurrentFunding,
        5 => ReferenceProviderKind::FundingPolicy,
        6 => ReferenceProviderKind::ProviderBasis,
        _ => return Err("unknown provider reference kind".to_owned()),
    };
    let present = flag(&f, 4)?;
    let mut values = [None; 5];
    for (slot, index) in [5, 7, 9, 11, 13].into_iter().enumerate() {
        let has_value = flag(&f, index)?;
        let bits = number::<u64>(&f, index + 1)?;
        if !has_value && bits != 0 {
            return Err("absent provider scalar carries value".to_owned());
        }
        values[slot] = has_value.then_some(bits);
        finite(values[slot])?;
    }
    let aux = [number(&f, 15)?, number(&f, 16)?];
    let identity = parse_identity(&f, 24, present, view)?;
    if !present && (values.iter().any(Option::is_some) || aux != [0, 0] || f[17] != "0") {
        return Err("absent provider row carries value".to_owned());
    }
    validate_provider(kind, present, &values, identity.as_ref())?;
    Ok(ReferenceProviderRow {
        kind,
        values,
        aux,
        age_us: number(&f, 17)?,
        cadence_us: number(&f, 18)?,
        availability: availability(number(&f, 19)?)?,
        coverage: coverage(flag(&f, 20)?, number(&f, 21)?, number(&f, 22)?)?,
        limitations: limitations(f[23])?,
        identity,
    })
}

fn parse_metric(value: &str) -> Result<ReferenceMetricRow, String> {
    let f = value.split(',').collect::<Vec<_>>();
    if f.len() != 13
        || number::<u8>(&f, 2)? != 1
        || number::<u16>(&f, 3)? != DataClass::V2DerivedMetric.code()
    {
        return Err("invalid reference metric row".to_owned());
    }
    let metric = MetricId::from_code(number(&f, 1)?).map_err(|_| "unknown reference metric")?;
    let formula = FormulaId::from_code(number(&f, 4)?).map_err(|_| "unknown reference formula")?;
    if !matches!(
        (metric, formula),
        (
            MetricId::SpotPerpetualBasis,
            FormulaId::SpotPerpetualBasisV1
        ) | (MetricId::MarkIndexPremium, FormulaId::MarkIndexPremiumV1)
            | (
                MetricId::ProviderBasisReconciliation,
                FormulaId::ProviderBasisReconciliationV1
            )
    ) {
        return Err("reference metric formula mismatch".to_owned());
    }
    let present = flag(&f, 7)?;
    let bits = number::<u64>(&f, 8)?;
    if !present && bits != 0 {
        return Err("absent metric carries value".to_owned());
    }
    let value_bits = present.then_some(bits);
    finite(value_bits)?;
    Ok(ReferenceMetricRow {
        metric,
        formula,
        unit: MeasurementUnit::from_code(f[5]).map_err(|_| "unknown reference unit")?,
        window_us: number(&f, 6)?,
        value_bits,
        observed_at_us: number(&f, 9)?,
        age_us: number(&f, 10)?,
        availability: availability(number(&f, 11)?)?,
        limitations: limitations(f[12])?,
    })
}

pub(super) fn parse_identity(
    f: &[&str],
    at: usize,
    present: bool,
    view: &ReferenceView,
) -> Result<Option<ReferenceIdentityRow>, String> {
    if !present {
        if f[at..at + 9] != ["0", "0", "-", "0", "0", "0", "0", "0", "0"] {
            return Err("absent row carries source identity".to_owned());
        }
        return Ok(None);
    }
    let pair = PairIdentity::new(f[at + 2]).map_err(|_| "invalid reference pair")?;
    let row = ReferenceIdentityRow {
        venue: VenueId::from_code(number(f, at)?).map_err(|_| "unknown reference venue")?,
        market_family: MarketFamily::from_code(number(f, at + 1)?)
            .map_err(|_| "unknown reference family")?,
        pair: pair.as_str().to_owned(),
        route: SourceRoute::from_code(number(f, at + 3)?).map_err(|_| "unknown reference route")?,
        provenance: IdentityProvenance::from_code(number(f, at + 4)?)
            .map_err(|_| "unknown reference provenance")?,
        generation: number(f, at + 5)?,
        sequence: number(f, at + 6)?,
        event_time_us: number(f, at + 7)?,
        receive_time_us: number(f, at + 8)?,
    };
    if row.venue != VenueId::Binance
        || row.event_time_us > row.receive_time_us
        || row.receive_time_us > view.published_at_us
    {
        return Err("invalid reference source identity".to_owned());
    }
    Ok(Some(row))
}

fn complete(view: &ReferenceView) -> bool {
    view.direct.len() == 2
        && view.provider.len() == 6
        && view.metrics.len() == 3
        && [
            ReferenceDirectKind::SpotTrade,
            ReferenceDirectKind::PerpetualTrade,
        ]
        .into_iter()
        .all(|kind| view.direct.iter().filter(|row| row.kind == kind).count() == 1)
        && [
            ReferenceProviderKind::MarkPrice,
            ReferenceProviderKind::IndexPrice,
            ReferenceProviderKind::EstimatedSettlement,
            ReferenceProviderKind::CurrentFunding,
            ReferenceProviderKind::FundingPolicy,
            ReferenceProviderKind::ProviderBasis,
        ]
        .into_iter()
        .all(|kind| view.provider.iter().filter(|row| row.kind == kind).count() == 1)
        && [
            MetricId::SpotPerpetualBasis,
            MetricId::MarkIndexPremium,
            MetricId::ProviderBasisReconciliation,
        ]
        .into_iter()
        .all(|metric| {
            view.metrics
                .iter()
                .filter(|row| row.metric == metric)
                .count()
                == 1
        })
        && (view.quality.is_empty()
            || (view.quality.len() == 2
                && [
                    v2_market_observation::ObservationFamily::FundingPolicy,
                    v2_market_observation::ObservationFamily::ProviderBasis,
                ]
                .into_iter()
                .all(|family| {
                    view.quality
                        .iter()
                        .filter(|row| row.family == family)
                        .count()
                        == 1
                })))
}
