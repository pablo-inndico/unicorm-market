//! Identity and age presentation; all values come from the decoded snapshot.
use super::{LiquidationView, age, wrap};
use ratatui::text::Line;
use v2_market_observation::{IdentityProvenance, liquidation::LiquidationRateBasis};

pub(super) fn append(lines: &mut Vec<Line<'static>>, view: &LiquidationView, width: u16) {
    if let Some(last) = view.snapshot.latest {
        wrap(
            lines,
            "Last enriched",
            &format!("{:?} {:?}", last.details.side, last.details.status),
            width,
        );
        let last_age = if view.latest_age_us.is_some() {
            format!("{} ms", age(view.latest_age_us))
        } else {
            "UNAVAILABLE (clock order)".to_owned()
        };
        wrap(lines, "Enriched age", &last_age, width);
        wrap(
            lines,
            "Input times",
            &format!(
                "received={}us event={}us trade={}us",
                last.sample.receive_time_us, last.sample.event_time_us, last.details.trade_time_us
            ),
            width,
        );
    } else {
        wrap(lines, "Last enriched", "no enriched input received", width);
    }
    if let Some(source) = view.snapshot.window.source {
        wrap(
            lines,
            "Source",
            &format!(
                "Binance USD-M {} | generation {}",
                source.pair.as_str(),
                source.source_generation
            ),
            width,
        );
        let provenance = match source.provenance {
            IdentityProvenance::PayloadVerified => "payload verified",
            IdentityProvenance::RouteConfigured => "route configured",
            IdentityProvenance::CompatibilityRoute => "compatibility route",
        };
        let sequence = view.snapshot.latest.map_or_else(
            || "unavailable".to_owned(),
            |last| {
                if last.sample.provider_sequence == 0 {
                    "unreported".to_owned()
                } else {
                    last.sample.provider_sequence.to_string()
                }
            },
        );
        wrap(
            lines,
            "Provenance",
            &format!("{provenance} | route=forced_order sequence={sequence}"),
            width,
        );
    } else {
        wrap(
            lines,
            "Source",
            &format!(
                "no received source | generation {}",
                view.snapshot.owner_generation
            ),
            width,
        );
    }
    let basis = match view.snapshot.window.rate_basis {
        LiquidationRateBasis::ReceivedSnapshotSpan => "received_snapshot_span",
    };
    wrap(lines, "Rate basis", basis, width);
}
