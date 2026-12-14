//! The live picture of the latest measurement, for the status file: how
//! the slow votes are split, the state of the move, the nearest ceiling
//! and floor and the raw readings. Agreement shares of the instant, not
//! probabilities; nothing here is read back by the flow.
use v2_direction_host::{Call, LiveRow, Measurement, PressureRow, ZoneRow};

use super::document::{object, real, text};

/// The latest measurement as the status file shows it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LiveView {
    pub(crate) row: LiveRow,
    pub(crate) ceiling: Option<ZoneRow>,
    pub(crate) floor: Option<ZoneRow>,
    /// The pressure on the band the price was visiting.
    pub(crate) pressure: Option<PressureRow>,
    /// Why the last measurement without a side named none.
    pub(crate) no_trade: Option<String>,
    /// The nearest significant floor and ceiling (`direction-host::level_map`).
    pub(crate) levels: v2_direction_host::LevelMap,
    /// Every reading against its own day (`entry-flow::conviction`).
    pub(crate) conviction: Option<v2_entry_flow::ConvictionReading>,
    /// How much the price moves (`entry-flow::activity`).
    pub(crate) activity: Option<v2_entry_flow::ActivityReading>,
}

impl LiveView {
    pub(crate) fn of(measurement: &Measurement) -> Self {
        let (ceiling, floor) = measurement.zone_rows();
        Self {
            row: LiveRow::of(measurement),
            ceiling,
            floor,
            pressure: measurement.pressure(),
            no_trade: match measurement.call() {
                Call::NoTrade(reason) => Some(format!("{reason:?}")),
                Call::Side { .. } => None,
            },
            levels: measurement.picture().levels,
            conviction: None,
            activity: None,
        }
    }

    /// The view with the activity the chain read at the same instant.
    pub(crate) const fn with_activity(
        mut self,
        activity: Option<v2_entry_flow::ActivityReading>,
    ) -> Self {
        self.activity = activity;
        self
    }

    /// The view with the conviction of the same instant.
    pub(crate) fn with_conviction(
        mut self,
        conviction: Option<v2_entry_flow::ConvictionReading>,
    ) -> Self {
        self.conviction = conviction;
        self
    }
}

/// The picture as a JSON value; `null` before the first measurement.
pub(crate) fn render(view: Option<&LiveView>) -> String {
    let Some(view) = view else {
        return "null".to_owned();
    };
    let row = &view.row;
    let maybe = |value: Option<f64>| value.map_or_else(|| "null".to_owned(), real);
    let zone = |zone: Option<ZoneRow>| {
        zone.map_or_else(
            || "null".to_owned(),
            |zone| {
                object(&[
                    ("distance_bps", real(zone.distance_bps)),
                    ("strength", real(zone.strength)),
                    ("held", zone.held.to_string()),
                    ("broken", zone.broken.to_string()),
                    ("absorbed_quote", real(zone.absorbed_quote)),
                    ("depth_ratio", real(zone.depth_ratio)),
                    ("refill_share", maybe(zone.refill_share)),
                ])
            },
        )
    };
    let rungs: Vec<String> = row.context_nets.iter().map(|net| maybe(*net)).collect();
    object(&[
        ("long_share", real(row.long_share)),
        ("short_share", real(row.short_share)),
        ("conflict", real(row.conflict)),
        ("context_for", real(row.context_for)),
        ("context_against", real(row.context_against)),
        ("thesis_net", maybe(row.thesis_net)),
        ("context_nets", format!("[{}]", rungs.join(","))),
        ("risk_net", maybe(row.risk_net)),
        ("timing_net", maybe(row.timing_net)),
        ("move_state", text(&row.move_state)),
        ("move_with", real(row.move_with)),
        ("move_against", real(row.move_against)),
        ("basis_bps", maybe(row.basis_bps)),
        ("liquidation_imbalance", maybe(row.liquidation_imbalance)),
        ("volume_ratio", maybe(row.volume_ratio)),
        ("approach_bps", maybe(row.approach_bps)),
        ("approach_change_bps", maybe(row.approach_change_bps)),
        ("ceiling", zone(view.ceiling)),
        ("floor", zone(view.floor)),
        ("pressure", pressure(view.pressure)),
        ("levels", super::live_levels::levels(&view.levels)),
        (
            "conviction",
            super::live_levels::conviction(view.conviction.as_ref()),
        ),
        ("activity", super::live_levels::activity(view.activity)),
        (
            "last_no_trade",
            view.no_trade
                .as_deref()
                .map_or_else(|| "null".to_owned(), text),
        ),
    ])
}

/// The pressure as a JSON value; `null` when the price visits no band.
fn pressure(row: Option<PressureRow>) -> String {
    let maybe = |value: Option<f64>| value.map_or_else(|| "null".to_owned(), real);
    row.map_or_else(
        || "null".to_owned(),
        |row| {
            object(&[
                ("low_price", real(row.low_price)),
                ("high_price", real(row.high_price)),
                ("from", row.from.to_string()),
                ("elapsed_us", row.elapsed_us.to_string()),
                ("pushed_quote", real(row.pushed_quote)),
                ("push_rate", real(row.push_rate)),
                ("depth_quote", maybe(row.depth_quote)),
                ("refill_ratio", maybe(row.refill_ratio)),
            ])
        },
    )
}
