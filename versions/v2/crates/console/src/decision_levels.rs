//! The level map and the conviction of the latest measurement, as the
//! run recorded them in the `live/levels` and `live/conviction` objects of
//! `status.json`. Nothing here measures the market: it maps recorded
//! values to display lines. Green leans up, red leans down.
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use serde_json::Value;

/// One recorded level.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LevelLine {
    pub distance_bps: f64,
    pub strength: f64,
    pub hold: f64,
    pub refill: f64,
    pub pulled_share: f64,
    pub absorbed_quote: f64,
}

/// The recorded levels and conviction.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picture {
    pub floor: Option<LevelLine>,
    pub ceiling: Option<LevelLine>,
    pub channel_bps: Option<f64>,
    pub conviction: Option<f64>,
    pub rank: Option<f64>,
    /// Every reading's z-score, largest first.
    pub scores: Vec<(String, f64)>,
}

fn level(status: &Value, path: &str) -> Option<LevelLine> {
    let real = |name: &str| {
        status
            .pointer(&format!("{path}/{name}"))
            .and_then(Value::as_f64)
    };
    Some(LevelLine {
        distance_bps: real("distance_bps")?,
        strength: real("strength")?,
        hold: real("hold").unwrap_or(0.0),
        refill: real("refill").unwrap_or(0.0),
        pulled_share: real("pulled_share").unwrap_or(0.0),
        absorbed_quote: real("absorbed_quote").unwrap_or(0.0),
    })
}

impl Picture {
    /// The picture of `status`, a parsed `status.json`.
    #[must_use]
    pub fn of(status: &Value) -> Self {
        let real = |path: &str| status.pointer(path).and_then(Value::as_f64);
        let mut scores: Vec<(String, f64)> = status
            .pointer("/live/conviction/scores")
            .and_then(Value::as_object)
            .map(|map| {
                map.iter()
                    .filter_map(|(name, z)| Some((name.clone(), z.as_f64()?)))
                    .collect()
            })
            .unwrap_or_default();
        scores.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
        Self {
            floor: level(status, "/live/levels/floor"),
            ceiling: level(status, "/live/levels/ceiling"),
            channel_bps: real("/live/levels/channel_width_bps"),
            conviction: real("/live/conviction/value"),
            rank: real("/live/conviction/rank"),
            scores,
        }
    }
}

fn lean(value: f64) -> Style {
    let color = if value > 0.0 {
        Color::Green
    } else if value < 0.0 {
        Color::Red
    } else {
        Color::Gray
    };
    Style::default().fg(color)
}

fn level_text(name: &str, level: Option<LevelLine>) -> String {
    level.map_or_else(
        || format!("{name}: none significant in the day yet"),
        |l| {
            format!(
                "{name} {:.1} bps · strength {:.2} (holds {:.0} %, refills {:.2}, pulled {:.0} %) · absorbed {:.2} M",
                l.distance_bps,
                l.strength,
                l.hold * 100.0,
                l.refill,
                l.pulled_share * 100.0,
                l.absorbed_quote / 1e6
            )
        },
    )
}

/// The level and conviction lines of the decision panel.
#[must_use]
pub fn lines(picture: &Picture, label: fn(&str) -> Span<'static>) -> Vec<Line<'static>> {
    let mut lines = vec![
        Line::from(vec![
            label("Levels"),
            Span::styled(level_text("ceiling", picture.ceiling), lean(-1.0)),
        ]),
        Line::from(vec![
            label(""),
            Span::styled(level_text("floor", picture.floor), lean(1.0)),
        ]),
    ];
    if let Some(width) = picture.channel_bps {
        lines.push(Line::from(vec![
            label(""),
            Span::raw(format!("channel {width:.1} bps wide")),
        ]));
    }
    let Some(value) = picture.conviction else {
        lines.push(Line::from(vec![
            label("Conviction"),
            Span::styled(
                "learning the day of each reading".to_owned(),
                Style::default().fg(Color::Gray),
            ),
        ]));
        return lines;
    };
    let rank = picture.rank.map_or_else(String::new, |r| {
        format!(" · stronger than {:.0} % of the day", r * 100.0)
    });
    let side = if value > 0.0 {
        "leans up"
    } else {
        "leans down"
    };
    lines.push(Line::from(vec![
        label("Conviction"),
        Span::styled(
            format!("{value:+.2} {side}"),
            lean(value).add_modifier(Modifier::BOLD),
        ),
        Span::raw(rank),
    ]));
    let mut spans = vec![label("")];
    for (name, z) in picture.scores.iter().take(8) {
        spans.push(Span::styled(format!("{name} {z:+.1}  "), lean(*z)));
    }
    lines.push(Line::from(spans));
    lines
}

#[cfg(test)]
mod spec {
    use super::{Picture, lines};
    use ratatui::text::Span;

    fn label(text: &str) -> Span<'static> {
        Span::raw(text.to_owned())
    }

    #[test]
    fn the_recorded_levels_and_conviction_become_lines() {
        let status: serde_json::Value = serde_json::from_str(
            r#"{"live":{"levels":{"floor":{"distance_bps":2.5,"strength":0.6,"hold":0.8,"refill":1.2,"pulled_share":0.1,"absorbed_quote":5000000},"ceiling":null,"channel_width_bps":null},
               "conviction":{"value":-0.31,"rank":0.93,"scores":{"floor":1.4,"thesis":-2.6}}}}"#,
        )
        .expect("json");
        let picture = Picture::of(&status);
        assert_eq!(picture.scores[0].0, "thesis");
        let text: Vec<String> = lines(&picture, label)
            .iter()
            .map(|line| line.spans.iter().map(|s| s.content.to_string()).collect())
            .collect();
        assert!(text[0].contains("ceiling: none"), "{text:?}");
        assert!(
            text[1].contains("floor 2.5 bps · strength 0.60 (holds 80 %"),
            "{text:?}"
        );
        assert!(
            text[2].contains("-0.31 leans down · stronger than 93 %"),
            "{text:?}"
        );
        assert!(text[3].contains("thesis -2.6"), "{text:?}");
    }

    #[test]
    fn before_the_day_is_known_it_says_so() {
        let picture = Picture::of(&serde_json::json!({"live": {"conviction": null}}));
        let text: Vec<String> = lines(&picture, label)
            .iter()
            .map(|line| line.spans.iter().map(|s| s.content.to_string()).collect())
            .collect();
        assert!(
            text.last().unwrap().contains("learning the day"),
            "{text:?}"
        );
    }
}
