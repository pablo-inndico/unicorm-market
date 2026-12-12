//! The status document and its JSON text. Pure: no clock, no file.
use v2_market_data_binance::{AdapterDrops, RouteHealth, SilenceRestarts};

use super::tally::TallyView;

/// One route of the intake as its adapter counts it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RouteView {
    pub(crate) name: &'static str,
    pub(crate) health: RouteHealth,
    pub(crate) reconnects: u64,
    /// Adapters started on the route; the counters are those of the last.
    pub(crate) adapters: u64,
    pub(crate) silence_restarts: SilenceRestarts,
    pub(crate) queue_drops: AdapterDrops,
}

/// What became of the records of one publisher.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct RecordCounts {
    pub(crate) published: u64,
    pub(crate) dropped: u64,
    pub(crate) written: u64,
    pub(crate) failed: u64,
    /// Panics of the publisher; the first one switches it off.
    pub(crate) failures: u64,
}

/// Whether the history seen so far covers the window of each role.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct WarmUp {
    /// Exchange time between the first and the last accepted event.
    pub(crate) observed_us: u64,
    pub(crate) timing: bool,
    pub(crate) risk: bool,
    pub(crate) thesis: bool,
    pub(crate) context: bool,
}

/// Everything one status document says.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct StatusView {
    pub(crate) process_started_us: u64,
    pub(crate) written_at_us: u64,
    pub(crate) settings_fingerprint: u64,
    pub(crate) routes: Vec<RouteView>,
    pub(crate) direction: RecordCounts,
    pub(crate) rejected: [u64; 3],
    /// `None` when the simulation chain is off.
    pub(crate) flow: Option<RecordCounts>,
    /// How the limit ledger started: `restored`, or why it was rejected.
    pub(crate) ledger: Option<String>,
    pub(crate) tally: TallyView,
    pub(crate) warm_up: WarmUp,
    /// Status documents that could not be written so far.
    pub(crate) write_failures: u64,
}

fn paths(counted: &std::collections::BTreeMap<String, u64>) -> Vec<(&str, u64)> {
    counted.iter().map(|(k, v)| (k.as_str(), *v)).collect()
}

/// `value` as a JSON string.
pub(super) fn text(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            control if u32::from(control) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", u32::from(control)));
            }
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

/// `value` as a JSON number; `null` when it is not finite.
pub(super) fn real(value: f64) -> String {
    if value.is_finite() {
        format!("{value}")
    } else {
        "null".to_owned()
    }
}

fn whole(value: Option<u64>) -> String {
    value.map_or_else(|| "null".to_owned(), |value| value.to_string())
}

pub(super) fn object<K: AsRef<str>>(fields: &[(K, String)]) -> String {
    let fields: Vec<String> = fields
        .iter()
        .map(|(key, value)| format!("{}:{value}", text(key.as_ref())))
        .collect();
    format!("{{{}}}", fields.join(","))
}

fn counts<K: AsRef<str>>(fields: &[(K, u64)]) -> String {
    let fields: Vec<(&str, String)> = fields
        .iter()
        .map(|(key, value)| (key.as_ref(), value.to_string()))
        .collect();
    object(&fields)
}

fn route(route: &RouteView) -> String {
    let (health, cause, detail) = match &route.health {
        RouteHealth::Running => ("running", None, None),
        RouteHealth::Recovering { cause, detail } => {
            ("recovering", Some(cause.as_str()), detail.as_deref())
        }
        RouteHealth::Dead => ("dead", None, None),
    };
    let optional = |value: Option<&str>| value.map_or_else(|| "null".to_owned(), text);
    let (silence, drops) = (&route.silence_restarts, &route.queue_drops);
    object(&[
        ("route", text(route.name)),
        ("health", text(health)),
        ("cause", optional(cause)),
        ("detail", optional(detail)),
        ("reconnects", route.reconnects.to_string()),
        ("adapters_started", route.adapters.to_string()),
        (
            "silence_restarts",
            counts(&[
                ("depth", silence.depth),
                ("trades", silence.trades),
                ("mark_price", silence.mark_price),
                ("liquidations", silence.liquidations),
                ("book_ticker", silence.book_ticker),
                ("route_idle", silence.route_idle),
            ]),
        ),
        (
            "queue_drops",
            counts(&[
                ("depth", drops.depth),
                ("trades", drops.trades),
                ("mark_prices", drops.mark_prices),
                ("liquidations", drops.liquidations),
                ("spot_trades", drops.spot_trades),
                ("spot_quotes", drops.spot_quotes),
                ("other", drops.other),
            ]),
        ),
    ])
}

fn records(counts_of: &RecordCounts) -> String {
    counts(&[
        ("published", counts_of.published),
        ("dropped", counts_of.dropped),
        ("written", counts_of.written),
        ("failed", counts_of.failed),
        ("publisher_failures", counts_of.failures),
    ])
}

/// The document of `view`: one JSON object on one line.
pub(crate) fn render(view: &StatusView) -> String {
    let (tally, flow) = (&view.tally, &view.tally.flow);
    let ready = |ready: bool| text(if ready { "ready" } else { "warming_up" });
    let routes: Vec<String> = view.routes.iter().map(route).collect();
    let verdicts: Vec<(&str, u64)> = flow.verdicts.iter().map(|(k, v)| (*k, *v)).collect();
    let vetoes: Vec<(&str, u64)> = flow
        .vetoes_by_rule
        .iter()
        .map(|(k, v)| (k.as_str(), *v))
        .collect();
    let chain = view.flow.as_ref().map_or_else(
        || "null".to_owned(),
        |published| {
            object(&[
                ("records", records(published)),
                ("uncounted_by_status", tally.uncounted.to_string()),
                (
                    "limit_ledger",
                    view.ledger
                        .as_deref()
                        .map_or_else(|| "null".to_owned(), text),
                ),
                ("candidates", flow.candidates.to_string()),
                ("verdicts", counts(&verdicts)),
                ("vetoes_by_rule", counts(&vetoes)),
                ("open_position", tally.open_position.to_string()),
                ("positions_resumed", flow.resumed.to_string()),
                (
                    "closed_trades",
                    object(&[
                        ("count", flow.closed_trades.to_string()),
                        ("net_quote", real(flow.net_quote)),
                        ("gross_quote", real(flow.gross_quote)),
                        ("net_bps", real(flow.net_bps)),
                        ("gross_bps", real(flow.gross_bps)),
                    ]),
                ),
                (
                    "paths",
                    object(&[
                        ("taker", counts(&paths(&flow.taker_paths))),
                        ("passive", counts(&paths(&flow.passive_paths))),
                    ]),
                ),
            ])
        },
    );
    object(&[
        ("format", text("unicorm-flow-status/1")),
        ("process_started_us", view.process_started_us.to_string()),
        ("written_at_us", view.written_at_us.to_string()),
        (
            "settings_fingerprint",
            text(&view.settings_fingerprint.to_string()),
        ),
        ("first_event_exchange_us", whole(tally.first_event_us)),
        ("last_event_exchange_us", whole(tally.last_event_us)),
        ("routes", format!("[{}]", routes.join(","))),
        ("direction_records", records(&view.direction)),
        (
            "warm_up",
            object(&[
                ("observed_us", view.warm_up.observed_us.to_string()),
                ("timing", ready(view.warm_up.timing)),
                ("risk", ready(view.warm_up.risk)),
                ("thesis", ready(view.warm_up.thesis)),
                ("context", ready(view.warm_up.context)),
                ("last_call", text(tally.last_call)),
            ]),
        ),
        ("live", super::live::render(tally.live.as_ref())),
        ("chain", chain),
        (
            "measurement_scope",
            tally.scope.as_deref().map_or_else(|| "null".into(), text),
        ),
        (
            "shadow_scope",
            tally.shadow_scope.as_deref().map_or_else(|| "null".into(), text),
        ),
        (
            "observation",
            object(&[
                (
                    "book",
                    text(match tally.book_age_us {
                        None => "unseen",
                        Some(_) if tally.book_observable => "observable",
                        Some(_) => "blind",
                    }),
                ),
                ("depth_age_us", whole(tally.book_age_us)),
                ("late", view.rejected[0].to_string()),
                ("duplicate", view.rejected[1].to_string()),
                ("foreign", view.rejected[2].to_string()),
            ]),
        ),
        (
            "shadow_authority",
            text(match tally.authority {
                1 => "waiting_for_storage",
                2 => "confirmed",
                3 => "foreign_scope",
                4 => "recovery_unconfirmed",
                5 => "transition_unconfirmed",
                6 => "transition_failed",
                _ => "unbound",
            }),
        ),
        ("status_write_failures", view.write_failures.to_string()),
    ])
}

#[cfg(test)]
#[path = "document_spec.rs"]
mod spec;
