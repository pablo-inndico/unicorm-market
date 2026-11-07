use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use v2_market_observation::{LimitationCode, MarketFamily, MetricId, TradeSide};

use super::limitation_name;
use crate::observation_view::model::{
    ObservationFamilyRow, ReferenceDirectKind, ReferenceDirectRow, ReferenceIdentityRow,
    ReferenceMetricRow, ReferenceProviderKind, ReferenceProviderRow, ReferenceView,
};

pub(super) fn lines(
    width: u16,
    view: &ReferenceView,
    families: &[ObservationFamilyRow],
) -> Vec<Line<'static>> {
    let compact = width < 108;
    let mut out = vec![Line::from(format!(
        " Reference snapshot · schema={} settings={}/{} published={}us",
        view.schema_version,
        view.settings_revision,
        view.settings_fingerprint,
        view.published_at_us
    ))];
    out.push(heading(
        if compact {
            " DIRECT · exchange observations "
        } else {
            " DIRECT PRICE FACTS · DIRECT_MARKET_EVENT "
        },
        Color::Cyan,
    ));
    out.extend(view.direct.iter().map(|row| direct_line(row, compact)));
    out.push(heading(
        if compact {
            " BINANCE · calculated aggregates "
        } else {
            " BINANCE AGGREGATES · PROVIDER_AGGREGATE_SAMPLE "
        },
        Color::Blue,
    ));
    out.extend(view.provider.iter().map(|row| provider_line(row, compact)));
    out.push(heading(
        if compact {
            " V2 METRICS · calculated once by runtime "
        } else {
            " V2 METRICS · V2_DERIVED_METRIC "
        },
        Color::Magenta,
    ));
    out.extend(view.metrics.iter().map(|row| metric_line(row, compact)));
    out.push(heading(
        " REFERENCE QUALITY · OPERATIONAL METADATA (NOT MARKET BEHAVIOR) ",
        Color::Yellow,
    ));
    out.extend(super::quality_rows::lines(compact, view, families));
    out
}
fn direct_line(row: &ReferenceDirectRow, compact: bool) -> Line<'static> {
    let name = match row.kind {
        ReferenceDirectKind::SpotTrade => "Spot executed",
        ReferenceDirectKind::PerpetualTrade => "Perpetual executed",
    };
    let value = row.price().zip(row.quantity()).map_or_else(
        || "not observed".to_owned(),
        |(price, quantity)| {
            format!(
                "{price:.8} quote/base · qty={quantity:.8} base · side={}",
                side(row.side)
            )
        },
    );
    value_line(
        name,
        row.identity.as_ref(),
        &value,
        ValueState {
            age: row.age_us,
            cadence: row.cadence_us,
            availability: row.availability,
            coverage: row.coverage,
            limitations: &row.limitations,
        },
        compact,
    )
}
fn provider_line(row: &ReferenceProviderRow, compact: bool) -> Line<'static> {
    let (name, value) = match row.kind {
        ReferenceProviderKind::MarkPrice => ("Mark price", scalar(row.value(0), "quote/base")),
        ReferenceProviderKind::IndexPrice => ("Index price", scalar(row.value(0), "quote/base")),
        ReferenceProviderKind::EstimatedSettlement => {
            ("Estimated settlement", scalar(row.value(0), "quote/base"))
        }
        ReferenceProviderKind::CurrentFunding => (
            "Current funding",
            format!(
                "rate={} · next={}",
                scalar(row.value(0), "ratio"),
                optional(row.aux[0], row.aux[1] == 1)
            ),
        ),
        ReferenceProviderKind::FundingPolicy => (
            "Funding policy",
            format!(
                "cap={} · floor={} · interval={}h",
                scalar(row.value(0), "ratio"),
                scalar(row.value(1), "ratio"),
                row.aux[0]
            ),
        ),
        ReferenceProviderKind::ProviderBasis => (
            "Provider basis",
            format!(
                "rate={} · abs={} · index={} · futures={} · annual={} · period={} · rev={}",
                scalar(row.value(0), "ratio"),
                scalar(row.value(1), "quote/base"),
                scalar(row.value(2), "quote/base"),
                scalar(row.value(3), "quote/base"),
                scalar(row.value(4), "ratio"),
                row.aux[0],
                row.aux[1]
            ),
        ),
    };
    value_line(
        name,
        row.identity.as_ref(),
        &value,
        ValueState {
            age: row.age_us,
            cadence: row.cadence_us,
            availability: row.availability,
            coverage: row.coverage,
            limitations: &row.limitations,
        },
        compact,
    )
}
fn metric_line(row: &ReferenceMetricRow, compact: bool) -> Line<'static> {
    let name = match row.metric {
        MetricId::SpotPerpetualBasis => "Spot/perpetual basis",
        MetricId::MarkIndexPremium => "Mark/index premium",
        MetricId::ProviderBasisReconciliation => "Provider/V2 reconciliation",
        _ => "Unsupported metric",
    };
    let value = row.value().map_or_else(
        || "UNAVAILABLE".to_owned(),
        |value| format!("{value:.8} {}", row.unit.label()),
    );
    let detail = if compact {
        format!(
            "{value} · v{} age={} lim={}",
            row.formula.code(),
            row.age_us,
            primary(&row.limitations)
        )
    } else {
        format!(
            "{value} · formula=v{} window={} observed={} age={} lim={}",
            row.formula.code(),
            row.window_us,
            row.observed_at_us,
            row.age_us,
            primary(&row.limitations)
        )
    };
    Line::from(format!(" {name:<25} {:<13} {detail}", row.availability))
}
fn value_line(
    name: &str,
    identity: Option<&ReferenceIdentityRow>,
    value: &str,
    state: ValueState<'_>,
    compact: bool,
) -> Line<'static> {
    let ValueState {
        age,
        cadence,
        availability,
        coverage,
        limitations,
    } = state;
    let source = identity.map_or_else(
        || "source=not observed".to_owned(),
        |id| format!("BINANCE/{} {}", family(id.market_family), id.pair),
    );
    let detail = if compact {
        format!("{value} {source} age={age} lim={}", primary(limitations))
    } else {
        identity.map_or_else(
            || {
                format!(
                    "{value} · {source} age={age} cadence={cadence} coverage={} v1 · {}",
                    coverage_text(coverage), primary(limitations)
                )
            },
            |id| {
                format!(
                    "{value} · {source} route={} provenance={} gen={} seq={} event={} recv={} age={age} cadence={cadence} coverage={} v1 · {}",
                    id.route.code(),
                    id.provenance.code(),
                    id.generation,
                    id.sequence,
                    id.event_time_us,
                    id.receive_time_us,
                    coverage_text(coverage),
                    primary(limitations)
                )
            },
        )
    };
    Line::from(format!(" {name:<25} {availability:<13} {detail}"))
}
struct ValueState<'a> {
    age: u64,
    cadence: u64,
    availability: &'a str,
    coverage: Option<(usize, usize)>,
    limitations: &'a [LimitationCode],
}
fn coverage_text(value: Option<(usize, usize)>) -> String {
    value.map_or_else(
        || "unavailable".to_owned(),
        |(retained, complete)| format!("{complete}/{retained} complete/retained"),
    )
}
fn heading(value: &'static str, color: Color) -> Line<'static> {
    Line::from(Span::styled(
        value,
        Style::default().fg(color).add_modifier(Modifier::BOLD),
    ))
}
fn scalar(value: Option<f64>, unit: &str) -> String {
    value.map_or_else(
        || "UNAVAILABLE".to_owned(),
        |value| format!("{value:.8} {unit}"),
    )
}
fn optional(value: u64, present: bool) -> String {
    if present {
        value.to_string()
    } else {
        "UNAVAILABLE".to_owned()
    }
}
fn family(value: MarketFamily) -> &'static str {
    match value {
        MarketFamily::Spot => "SPOT",
        MarketFamily::UsdM => "USD-M",
        MarketFamily::CoinM => "COIN-M",
    }
}
fn side(value: Option<TradeSide>) -> &'static str {
    match value {
        Some(TradeSide::Buy) => "BUY",
        Some(TradeSide::Sell) => "SELL",
        None => "UNAVAILABLE",
    }
}
fn primary(values: &[LimitationCode]) -> &'static str {
    values.first().copied().map_or("none", limitation_name)
}
