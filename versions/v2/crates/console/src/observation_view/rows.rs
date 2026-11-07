use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use v2_market_observation::{MarketFamily, MetricId, ObservationFamily, VenueId};

use super::model::{ObservationFamilyRow, ObservationMetricRow, ObservationViewSnapshot};

pub(super) fn lines(width: u16, snapshot: &ObservationViewSnapshot) -> Vec<Line<'static>> {
    let compact_layout = width < 108;
    let mut lines = vec![Line::from(vec![
        Span::styled(
            " Snapshot ",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(format!(
            "schema={} settings={}/{} published={} us",
            snapshot.schema_version,
            snapshot.settings_revision,
            snapshot.settings_fingerprint,
            snapshot.published_at_us
        )),
    ])];
    if let Some(source) = snapshot
        .sources
        .iter()
        .find(|source| source.family == ObservationFamily::ExecutedTrade)
    {
        lines.push(if compact_layout {
            compact_source(source)
        } else {
            wide_source(source)
        });
    }
    if let Some(value) = snapshot
        .coverage
        .iter()
        .find(|value| value.family == ObservationFamily::ExecutedTrade)
    {
        lines.push(if compact_layout {
            Line::from(format!(
                " Coverage non-RPI {}/{} complete/retained",
                value.complete, value.retained,
            ))
        } else {
            Line::from(format!(
                " Non-RPI coverage  complete={:<8} retained={:<8}",
                value.complete, value.retained,
            ))
        });
    }
    if !snapshot.metrics.is_empty() {
        if compact_layout {
            lines.push(Line::from(
                " Metric               state          value                age/lim",
            ));
            lines.extend(snapshot.metrics.iter().map(compact_metric));
        } else {
            lines.push(Line::from(
                " Metric / formula          state          value                 window(us) observed/age(us)       limitations",
            ));
            lines.extend(snapshot.metrics.iter().map(wide_metric));
        }
    }
    if compact_layout {
        lines.push(Line::from(
            " Family                 state          obs/lost   queue      age(us)   limitations",
        ));
        lines.extend(snapshot.families.iter().map(compact));
    } else {
        lines.push(Line::from(" Family                 state          gen/seq       obs/lost  queue/hw   age/cad(us)      q-age/max      proc/max       fair   rec q/hw drop seg/rows  limits"));
        lines.extend(snapshot.families.iter().map(wide));
    }
    lines
}

fn compact_source(source: &super::model::ObservationSourceRow) -> Line<'static> {
    Line::from(format!(
        " Source {} {} gen={} venue={} route={} provenance={}",
        market_family_name(source.market_family),
        source.pair,
        source.source_generation,
        venue_name(source.venue),
        source.route.code(),
        source.provenance.code(),
    ))
}

fn wide_source(source: &super::model::ObservationSourceRow) -> Line<'static> {
    Line::from(format!(
        " Executed source  {:<7} {:<6} {:<12} route={:<2} provenance={:<2} generation={}",
        venue_name(source.venue),
        market_family_name(source.market_family),
        source.pair,
        source.route.code(),
        source.provenance.code(),
        source.source_generation,
    ))
}

fn compact_metric(row: &ObservationMetricRow) -> Line<'static> {
    let value = row.value().map_or_else(
        || "UNAVAILABLE".to_owned(),
        |value| format!("{value:.8} {}", row.unit.label()),
    );
    let limitation = row
        .limitations
        .first()
        .map_or_else(|| "none".to_owned(), u16::to_string);
    Line::from(vec![
        Span::raw(format!(" {:<20}", compact_metric_name(row.metric))),
        state(row.availability),
        Span::raw(format!(
            " {:<20} age={} lim={}",
            value, row.age_us, limitation,
        )),
    ])
}

fn wide_metric(row: &ObservationMetricRow) -> Line<'static> {
    let value = row.value().map_or_else(
        || "UNAVAILABLE".to_owned(),
        |value| format!("{value:.8} {}", row.unit.label()),
    );
    Line::from(vec![
        Span::raw(format!(
            " {:<26}",
            format!("{} · f{}", metric_name(row.metric), row.formula.code())
        )),
        state(row.availability),
        Span::raw(format!(
            " {:<21} {:>11} {:>10}/{:<10}   {}",
            value,
            row.window_us,
            row.observed_at_us,
            row.age_us,
            code_list(&row.limitations),
        )),
    ])
}

fn compact(row: &ObservationFamilyRow) -> Line<'static> {
    Line::from(vec![
        Span::raw(format!(" {:<22}", family_name(row.family))),
        state(row.availability),
        Span::raw(format!(
            "  {:>5}/{:<5} {:>3}/{:<3} {:>10}   {}",
            row.observed,
            row.lost,
            row.queue_depth,
            row.queue_capacity,
            row.freshness_us,
            limitations(row),
        )),
    ])
}

fn wide(row: &ObservationFamilyRow) -> Line<'static> {
    Line::from(vec![
        Span::raw(format!(" {:<22}", family_name(row.family))),
        state(row.availability),
        Span::raw(format!(
            " {:>3}/{:<8} {:>5}/{:<5} {:>3}/{:<3} {:>7}/{:<7} {:>7}/{:<7} {:>7}/{:<7} {:>5}  {:>3}/{:<3} {:>4} {:>3}/{:<5}  {}",
            row.generation,
            row.last_sequence,
            row.observed,
            row.lost,
            row.queue_depth,
            row.queue_high_water,
            row.freshness_us,
            row.observed_cadence_us,
            row.queue_age_us,
            row.queue_age_max_us,
            row.processing_latency_us,
            row.processing_latency_max_us,
            row.fair_service_turns,
            row.recorder_queue_depth,
            row.recorder_queue_high_water,
            row.recorder_drops,
            row.recorder_segments,
            row.recorder_records,
            limitations(row),
        )),
    ])
}

fn state(value: &'static str) -> Span<'static> {
    let color = match value {
        "AUTHORITATIVE" => Color::Green,
        "WARMING" | "PARTIAL" => Color::Yellow,
        _ => Color::Red,
    };
    Span::styled(
        format!("{value:<14}"),
        Style::default().fg(color).add_modifier(Modifier::BOLD),
    )
}

fn limitations(row: &ObservationFamilyRow) -> String {
    let mut values = row
        .limitations
        .iter()
        .map(u16::to_string)
        .collect::<Vec<_>>();
    if row.loss_boundaries > 0 {
        values.push(format!("loss={}", row.loss_boundaries));
    }
    if row.lineage_overflow > 0 {
        values.push(format!("overflow={}", row.lineage_overflow));
    }
    if row.coalesced > 0 {
        values.push(format!("coal={}", row.coalesced));
    }
    if row.recoveries > 0 {
        values.push(format!("recov={}", row.recoveries));
    }
    if !row.recorder_available {
        values.push("recorder-off".to_owned());
    }
    if values.is_empty() {
        "none".to_owned()
    } else {
        values.join(",")
    }
}

fn code_list(values: &[u16]) -> String {
    if values.is_empty() {
        "none".to_owned()
    } else {
        values
            .iter()
            .map(u16::to_string)
            .collect::<Vec<_>>()
            .join(",")
    }
}
fn metric_name(value: MetricId) -> &'static str {
    match value {
        MetricId::RpiExecutedQuantity => "RPI executed quantity",
        MetricId::RpiExecutedShare => "RPI executed share",
        MetricId::SpotPerpetualBasis => "Spot/perpetual basis",
        MetricId::MarkIndexPremium => "Mark/index premium",
        MetricId::OpenInterestChange => "Open-interest change",
        MetricId::LiquidationIntensity => "Liquidation intensity",
        MetricId::GlobalAccountRatioChange => "Global account-ratio change",
        MetricId::TopTraderAccountRatioChange => "Top-account ratio change",
        MetricId::TopTraderPositionRatioChange => "Top-position ratio change",
        MetricId::ProviderBasisReconciliation => "Provider/V2 basis reconciliation",
        MetricId::OpenInterestMarkedQuoteAmount => "Marked open-interest amount",
    }
}
fn compact_metric_name(value: MetricId) -> &'static str {
    match value {
        MetricId::RpiExecutedQuantity => "RPI quantity",
        MetricId::RpiExecutedShare => "RPI share",
        MetricId::SpotPerpetualBasis => "Spot/perp basis",
        MetricId::MarkIndexPremium => "Mark/index premium",
        MetricId::OpenInterestChange => "Open-interest change",
        MetricId::LiquidationIntensity => "Liquidation intensity",
        MetricId::GlobalAccountRatioChange => "Global ratio change",
        MetricId::TopTraderAccountRatioChange => "Top-account change",
        MetricId::TopTraderPositionRatioChange => "Top-position change",
        MetricId::ProviderBasisReconciliation => "Basis reconciliation",
        MetricId::OpenInterestMarkedQuoteAmount => "Marked OI amount",
    }
}

fn venue_name(value: VenueId) -> &'static str {
    match value {
        VenueId::Binance => "BINANCE",
    }
}

fn market_family_name(value: MarketFamily) -> &'static str {
    match value {
        MarketFamily::Spot => "SPOT",
        MarketFamily::UsdM => "USD-M",
        MarketFamily::CoinM => "COIN-M",
    }
}

fn family_name(value: ObservationFamily) -> &'static str {
    match value {
        ObservationFamily::ExecutedTrade => "Executed trade",
        ObservationFamily::RpiDepth => "RPI depth",
        ObservationFamily::ReferencePrice => "Reference price",
        ObservationFamily::ForcedLiquidation => "Forced liquidation",
        ObservationFamily::CurrentOpenInterest => "Current open interest",
        ObservationFamily::HistoricalOpenInterest => "Historical open interest",
        ObservationFamily::GlobalAccountRatio => "Global account ratio",
        ObservationFamily::TopTraderAccountRatio => "Top trader accounts",
        ObservationFamily::TopTraderPositionRatio => "Top trader positions",
        ObservationFamily::DerivedMetric => "Derived metric",
        ObservationFamily::FundingPolicy => "Funding policy",
        ObservationFamily::ProviderBasis => "Provider basis",
    }
}
