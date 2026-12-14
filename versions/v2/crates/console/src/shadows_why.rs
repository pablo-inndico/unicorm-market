//! The recorded reasons of a shadow position, in words: what opened it
//! and what closed it, from the keys the supervisor wrote
//! (`execution-store::flow_supervisor_row`). Formatting only.

fn word<'a>(detail: &'a str, key: &str) -> Option<&'a str> {
    detail
        .split(';')
        .find_map(|pair| pair.strip_prefix(key)?.strip_prefix('='))
}

fn field(detail: &str, key: &str) -> Option<f64> {
    word(detail, key).and_then(|value| value.parse().ok())
}

/// A rate in quote per second, short: `234k/s`, `1.39M/s`.
fn rate(value: f64) -> String {
    if value >= 1_000_000.0 {
        format!("{:.2}M/s", value / 1_000_000.0)
    } else {
        format!("{:.0}k/s", value / 1_000.0)
    }
}

/// The push of `prefix`: who pushed, how fast, what the band put back.
fn push(detail: &str, prefix: &str) -> Option<String> {
    let from = field(detail, &format!("{prefix}push_from"))?;
    let who = if from > 0.0 { "buyers" } else { "sellers" };
    let speed = field(detail, &format!("{prefix}push_rate")).map_or_else(String::new, rate);
    let refill = field(detail, &format!("{prefix}push_refill")).map_or_else(
        || "no refill read".to_owned(),
        |r| {
            let verb = if r >= 1.0 {
                "absorbed"
            } else if r < 0.0 {
                "gave"
            } else {
                "partly refilled"
            };
            format!("band {verb} (refill {r:+.2})")
        },
    );
    Some(format!("{who} {speed}, {refill}"))
}

fn context(detail: &str, prefix: &str) -> String {
    let mut parts = Vec::new();
    let pick = |key: &str| field(detail, &format!("{prefix}{key}"));
    if let (Some(floor), Some(ceiling)) = (pick("floor_bps"), pick("ceiling_bps")) {
        parts.push(format!("floor {floor:.1} / ceiling {ceiling:.1} bps away"));
    }
    if let Some(basis) = pick("basis_bps") {
        parts.push(format!("spot−perp {basis:+.1} bps"));
    }
    if let Some(volume) = pick("volume_ratio") {
        parts.push(format!("volume {volume:.1}× the day"));
    }
    if let Some(liq) = pick("liquidation_imbalance") {
        parts.push(format!("liquidations {liq:+.2}"));
    }
    if let Some(range) = pick("range_position") {
        parts.push(format!("at {:.0} % of range", range * 100.0));
    }
    parts.join(" · ")
}

/// The readings that weighed most, as `name z`.
fn scores(detail: &str) -> String {
    detail
        .split(';')
        .filter_map(|pair| {
            let (key, value) = pair.strip_prefix("z_")?.split_once('=')?;
            Some(format!("{key} {:+.1}", value.parse::<f64>().ok()?))
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn conviction(detail: &str) -> String {
    let value = field(detail, "conviction").map_or_else(|| "—".to_owned(), |c| format!("{c:+.2}"));
    let rank = field(detail, "rank").map_or_else(String::new, |r| {
        format!(", above {:.0} % of the day", r * 100.0)
    });
    format!("conviction {value}{rank}")
}

/// An addition or a reduction in a few words.
#[must_use]
pub fn change(at_us: u64, verdict: &str, detail: &str) -> String {
    let (before, after) = (field(detail, "before_quote"), field(detail, "after_quote"));
    let size = match (before, after) {
        (Some(b), Some(a)) => format!("{b:.0}→{a:.0} $"),
        _ => String::new(),
    };
    let word = if verdict == "Added" {
        "added"
    } else {
        "reduced"
    };
    format!(
        "{} {word} {size} ({})",
        crate::decision_view::clock(at_us),
        conviction(detail)
    )
}

/// Why the position opened, in words; `—` when it was not recorded.
#[must_use]
pub fn opened(detail: &str) -> String {
    let Some(trigger) = word(detail, "trigger") else {
        return "— (not recorded by this version)".to_owned();
    };
    if trigger == "conviction" {
        return format!("{} · strongest: {}", conviction(detail), scores(detail));
    }
    let mut text = match trigger {
        "pullback" => "pullback the support absorbed".to_owned(),
        "fusion" => "fusion named the side".to_owned(),
        other => other.to_owned(),
    };
    if let Some(seen) = push(detail, "") {
        text.push_str(&format!(" · {seen}"));
    }
    if let Some(ahead) = field(detail, "ahead_rate") {
        if ahead > 0.0 {
            text.push_str(&format!(" · wall ahead absorbed up to {}", rate(ahead)));
        } else {
            text.push_str(" · nothing absorbed ahead");
        }
    }
    let around = context(detail, "");
    if !around.is_empty() {
        text.push_str(&format!(" · {around}"));
    }
    text
}

/// What closed the position, in words, after its recorded reason.
#[must_use]
pub fn closed(detail: &str) -> String {
    let mut text = match word(detail, "reason") {
        Some("absorbed") => "wall ahead absorbed a push in favour (take profit)".to_owned(),
        Some("behind_gave") => "wall behind gave under a push against (cut)".to_owned(),
        Some("stop") => "volatility stop".to_owned(),
        Some("deadline") => "one hour passed".to_owned(),
        Some("conviction_turned") => {
            format!(
                "evidence turned: {} · strongest: {}",
                conviction(detail),
                scores(detail)
            )
        }
        Some(other) => other.to_owned(),
        None => return "still open".to_owned(),
    };
    if let Some(seen) = push(detail, "exit_") {
        text.push_str(&format!(" · {seen}"));
    }
    text
}

/// The recorded close reason as a short phrase.
#[must_use]
pub fn reason_words(reason: &str) -> &str {
    match reason {
        "absorbed" => "wall ahead absorbed (take profit)",
        "behind_gave" => "wall behind gave (cut)",
        "stop" => "volatility stop",
        "deadline" => "one hour passed",
        "conviction_turned" => "evidence turned (exit)",
        "open" => "still open",
        "stopped" => "run stopped while open",
        other => other,
    }
}

#[cfg(test)]
mod spec {
    use super::{closed, opened};

    #[test]
    fn the_reasons_read_in_words() {
        let detail = "mid=1;trigger=pullback;ahead_rate=1390000;push_from=-1;push_rate=234000;\
                      push_refill=2.75;floor_bps=3.9;ceiling_bps=1.1;reason=behind_gave;\
                      exit_push_from=1;exit_push_rate=950000";
        let open = opened(detail);
        assert!(
            open.starts_with("pullback the support absorbed · sellers 234k/s"),
            "{open}"
        );
        assert!(open.contains("wall ahead absorbed up to 1.39M/s"), "{open}");
        assert!(open.contains("floor 3.9 / ceiling 1.1 bps away"), "{open}");
        let close = closed(detail);
        assert!(close.contains("(cut) · buyers 950k/s"), "{close}");
        assert!(close.contains("no refill read"), "{close}");
        assert!(opened("mid=1").starts_with("—"));
    }
}
