//! The level map and the conviction of the latest measurement, for the
//! status file. Display only: nothing here is read back by the flow.
use v2_direction_host::{Level, LevelMap};
use v2_entry_flow::ConvictionReading;

use super::document::{object, real};

fn level(level: Option<Level>) -> String {
    level.map_or_else(
        || "null".to_owned(),
        |level| {
            object(&[
                ("distance_bps", real(level.distance_bps)),
                ("strength", real(level.strength)),
                ("hold", real(level.hold)),
                ("refill", real(level.refill)),
                ("pulled_share", real(level.pulled_share)),
                ("absorbed_quote", real(level.absorbed_quote)),
                ("liquidated_quote", real(level.liquidated_quote)),
            ])
        },
    )
}

/// The floor, the ceiling and the channel width; `null` parts unknown.
pub(super) fn levels(map: &LevelMap) -> String {
    object(&[
        ("floor", level(map.floor)),
        ("ceiling", level(map.ceiling)),
        (
            "channel_width_bps",
            map.channel_width_bps()
                .map_or_else(|| "null".to_owned(), real),
        ),
    ])
}

/// The conviction with its rank and every reading's z-score, largest
/// first; `null` until enough readings know their day.
pub(super) fn conviction(reading: Option<&ConvictionReading>) -> String {
    reading.map_or_else(
        || "null".to_owned(),
        |reading| {
            let scores: Vec<(&str, String)> = reading
                .scores
                .iter()
                .map(|(name, z)| (*name, real(*z)))
                .collect();
            object(&[
                ("value", real(reading.value)),
                ("rank", reading.rank.map_or_else(|| "null".to_owned(), real)),
                ("history_us", reading.history_us.to_string()),
                ("scores", object(&scores)),
            ])
        },
    )
}

/// How much the price moves; `null` until the barrier window is covered.
pub(super) fn activity(reading: Option<v2_entry_flow::ActivityReading>) -> String {
    let maybe = |value: Option<f64>| value.map_or_else(|| "null".to_owned(), real);
    reading.map_or_else(
        || "null".to_owned(),
        |a| {
            object(&[
                ("sigma_bps", real(a.sigma_bps)),
                ("fast_bps", maybe(a.fast_bps)),
                ("expansion", maybe(a.expansion)),
                ("rank", maybe(a.rank)),
                ("room", real(a.room)),
            ])
        },
    )
}

#[cfg(test)]
mod spec {
    use v2_direction_host::{Level, LevelMap};
    use v2_entry_flow::ConvictionReading;

    #[test]
    fn the_levels_and_the_conviction_render_as_json() {
        let map = LevelMap {
            floor: Some(Level {
                distance_bps: 4.0,
                strength: 0.5,
                ..Level::default()
            }),
            ceiling: None,
        };
        let text = super::levels(&map);
        assert!(text.contains("\"distance_bps\":4"), "{text}");
        assert!(
            text.contains("\"ceiling\":null") && text.contains("\"channel_width_bps\":null"),
            "{text}"
        );
        let reading = ConvictionReading {
            value: -0.3,
            rank: Some(0.95),
            scores: vec![("thesis", -2.0), ("floor", 1.0)],
            ..ConvictionReading::default()
        };
        let text = super::conviction(Some(&reading));
        assert!(text.contains("\"rank\":0.95"), "{text}");
        assert!(text.contains("\"thesis\":-2"), "{text}");
        assert_eq!(super::conviction(None), "null");
    }
}
