use super::super::reference::limitation_name;
use super::LiquidationView;
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use v2_market_observation::{
    LimitationCode as L, ObservationAvailability as A, liquidation::LiquidationQuantityUnit,
};
use v2_runtime_core::{micros_to_millis_floor, micros_to_seconds};
#[path = "identity.rs"]
mod identity;

pub(super) fn lines(width: u16, view: &LiquidationView) -> Vec<Line<'static>> {
    let v = &view.snapshot.window;
    let compact = width < 80;
    let status = match v.availability {
        A::Partial => "PARTIAL",
        A::Warming => "WARMING",
        A::Stale => "STALE",
        A::Unavailable => "UNAVAILABLE",
        A::Authoritative => "INVALID AUTHORITY",
    };
    let color = match v.availability {
        A::Partial => Color::Yellow,
        A::Warming => Color::DarkGray,
        _ => Color::Red,
    };
    let title = Style::default()
        .fg(Color::Yellow)
        .add_modifier(Modifier::BOLD);
    let mut lines = if compact {
        vec![
            Line::styled(" OBSERVED LIQUIDATIONS", title),
            Line::styled(" PARTIAL_PROVIDER_COVERAGE", title),
        ]
    } else {
        vec![Line::styled(
            " OBSERVED LIQUIDATIONS | PARTIAL_PROVIDER_COVERAGE",
            title,
        )]
    };
    lines.push(Line::from(vec![
        Span::raw(format!(" {:<14}", "State")),
        Span::styled(format!("{status:<12}"), Style::default().fg(color)),
        Span::raw(if compact {
            " AS ASSESSED".to_owned()
        } else {
            format!(" AS ASSESSED | formula {}", v.formula_version)
        }),
    ]));
    if compact {
        wrap(
            &mut lines,
            "Received span",
            &format!(
                "window={}s span={}s formula={}",
                number(micros_to_seconds(v.window_us)),
                number(micros_to_seconds(v.covered_span_us)),
                v.formula_version
            ),
            width,
        );
        wrap(
            &mut lines,
            "Derived ages",
            &format!(
                "input={}ms assessed={}ms",
                age(view.input_age_us),
                age(view.assessment_age_us)
            ),
            width,
        );
    } else {
        lines.push(Line::from(format!(
            " {:<14}window {:>10} s  span {:>10} s",
            "Received span",
            number(micros_to_seconds(v.window_us)),
            number(micros_to_seconds(v.covered_span_us))
        )));
        lines.push(Line::from(format!(
            " {:<14}input {:>17} ms  assessed {:>17} ms",
            "Derived ages",
            age(view.input_age_us),
            age(view.assessment_age_us)
        )));
    }
    if (view.snapshot.latest.is_some() && view.latest_age_us.is_none())
        || (v.last_input_receive_time_us.is_some() && view.input_age_us.is_none())
        || (v.assessed_at_us != 0 && view.assessment_age_us.is_none())
    {
        if compact {
            wrap(
                &mut lines,
                "Clock",
                "age unavailable - clock order | AS ASSESSED",
                width,
            );
        } else {
            lines.push(Line::from(Span::styled(
                " age unavailable - clock order | values AS ASSESSED",
                Style::default().fg(Color::Yellow),
            )));
        }
    }
    let (side_width, value_width) = if compact { (10, 14) } else { (14, 18) };
    lines.push(Line::from(format!(
        " {:<side_width$}{:>9}{:>value_width$}{:>value_width$}",
        "ORDER SIDE",
        "SNAPSHOTS",
        "NOTIONAL quote",
        if compact {
            "RATE quote/s"
        } else {
            "INTENSITY quote/s"
        }
    )));
    for (side, label) in v.sides.iter().zip(["BUY", "SELL"]) {
        lines.push(Line::from(format!(
            " {label:<side_width$}{:>9}{:>value_width$}{:>value_width$}",
            side.samples,
            side.notional.map_or_else(|| "-".to_owned(), number),
            side.intensity.map_or_else(|| "-".to_owned(), number)
        )));
    }
    let causes = v
        .limitations
        .iter()
        .filter(|code| *code != L::PartialProviderCoverage)
        .map(limitation_name)
        .collect::<Vec<_>>()
        .join("; ");
    let side_quality = v
        .sides
        .iter()
        .zip(["BUY", "SELL"])
        .map(|(side, label)| {
            let extras = side
                .limitations
                .iter()
                .filter(|code| !v.limitations.contains(*code))
                .map(limitation_name)
                .collect::<Vec<_>>()
                .join("; ");
            format!(
                "{label}: {}",
                if side.samples == 0 {
                    "no retained snapshots"
                } else if extras.is_empty() {
                    "none"
                } else {
                    &extras
                }
            )
        })
        .collect::<Vec<_>>()
        .join(" | ");
    wrap(&mut lines, "Side quality", &side_quality, width);
    wrap(
        &mut lines,
        "Cause",
        if causes.is_empty() {
            "provider snapshots; coverage remains incomplete"
        } else {
            &causes
        },
        width,
    );
    identity::append(&mut lines, view, width);
    if let Some(last) = view.snapshot.latest {
        let d = last.details;
        if compact {
            wrap(
                &mut lines,
                "Prices",
                &format!(
                    "average={} order={} quote/base",
                    number(d.average_price),
                    number(d.order_price)
                ),
                width,
            );
        } else {
            lines.push(Line::from(format!(
                " {:<14}average {:>12} order {:>12} quote/base",
                "Prices",
                number(d.average_price),
                number(d.order_price)
            )));
        }
        let unit = match d.quantity_unit {
            LiquidationQuantityUnit::BaseAsset => "Qty base",
            LiquidationQuantityUnit::Contracts => "Qty contracts",
        };
        if compact {
            wrap(
                &mut lines,
                unit,
                &format!(
                    "original={} last={} cumulative={}",
                    number(d.original_quantity),
                    number(d.last_filled_quantity),
                    number(d.filled_quantity)
                ),
                width,
            );
        } else {
            lines.push(Line::from(format!(
                " {unit:<14}original {:>12} last {:>12} cumulative {:>12}",
                number(d.original_quantity),
                number(d.last_filled_quantity),
                number(d.filled_quantity)
            )));
        }
    }

    lines
}

fn number(value: f64) -> String {
    if value != 0.0 && (value.abs() < 0.0001 || value.abs() >= 10_000_000.0) {
        format!("{value:.3e}")
    } else {
        let decimal = format!("{value:.4}");
        if decimal.len() > 12 {
            format!("{value:.3e}")
        } else {
            decimal
        }
    }
}
fn age(value: Option<u64>) -> String {
    value.map_or_else(
        || "-".to_owned(),
        |value| micros_to_millis_floor(value).to_string(),
    )
}
fn wrap(lines: &mut Vec<Line<'static>>, label: &str, text: &str, width: u16) {
    let mut row = format!(" {label:<14}");
    for word in text.split_whitespace() {
        if row.len() + word.len() + 1 > usize::from(width).max(40) {
            lines.push(Line::from(row));
            row = "               ".to_owned();
        }
        if row.len() > 15 {
            row.push(' ');
        }
        row.push_str(word);
    }
    lines.push(Line::from(row));
}
