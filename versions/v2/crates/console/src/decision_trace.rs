//! The last hour of the run as chart points, read from its logs.
//!
//! Each direction record gives the recorded mid, the nearest ceiling and
//! floor as distances from that mid, and the recorded net of each slow
//! role. A zone is drawn at `mid × (1 ± distance_bps / 10 000)`: the
//! level the recorded distance names, with no other derivation. Each
//! candidate of the chain log is a mark at its recorded mid, and so is
//! each opening and closing of the shadow position.
use v2_direction_host::LogRecord;
use v2_execution_store::FlowRow;

/// How far back the chart reaches.
pub const WINDOW_US: u64 = 60 * 60 * 1_000_000;

/// Points as (minutes before the newest record, value).
pub type Points = Vec<(f64, f64)>;

/// A candidate of the chain log at its recorded mid.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub minutes: f64,
    pub mid: f64,
    pub fusion: bool,
    pub short: bool,
    pub verdict: String,
    /// A row of the shadow position: `Opened` or `Closed`.
    pub position: bool,
}

/// What the charts of the decision panel draw.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trace {
    pub price: Points,
    pub ceiling: Points,
    pub floor: Points,
    /// Thesis and the three context rungs, in % of a full vote.
    pub votes: Vec<(&'static str, Points)>,
    pub marks: Vec<Mark>,
    /// The shadow positions as lines from entry to exit.
    pub trips: Vec<crate::decision_trips::Trip>,
}

fn minutes(at_us: u64, newest_us: u64) -> f64 {
    -((newest_us.saturating_sub(at_us)) as f64) / 60_000_000.0
}

fn level(mid: f64, distance_bps: f64, sign: f64) -> f64 {
    mid * (1.0 + sign * distance_bps / 10_000.0)
}

fn mid_of(detail: &str) -> Option<f64> {
    detail
        .split(';')
        .find_map(|pair| pair.strip_prefix("mid="))
        .and_then(|value| value.parse().ok())
}

impl Trace {
    /// The records of the last `WINDOW_US` before the newest one.
    #[must_use]
    pub fn new(records: &[LogRecord], rows: &[FlowRow]) -> Self {
        let Some(newest) = records.iter().map(|record| record.instant_us).max() else {
            return Self::default();
        };
        let since = newest.saturating_sub(WINDOW_US);
        let names = ["thesis", "ctx short", "ctx mid", "ctx long"];
        let mut trace = Self {
            votes: names.iter().map(|name| (*name, Vec::new())).collect(),
            ..Self::default()
        };
        for record in records.iter().filter(|record| record.instant_us >= since) {
            let Some(mid) = record.reference_price else {
                continue;
            };
            let x = minutes(record.instant_us, newest);
            trace.price.push((x, mid));
            if let Some(zone) = record.ceiling {
                trace.ceiling.push((x, level(mid, zone.distance_bps, 1.0)));
            }
            if let Some(zone) = record.floor {
                trace.floor.push((x, level(mid, zone.distance_bps, -1.0)));
            }
            let [short, middle, long] = record.live.context_nets;
            let nets = [record.live.thesis_net, short, middle, long];
            for ((_, points), net) in trace.votes.iter_mut().zip(nets) {
                if let Some(net) = net {
                    points.push((x, 100.0 * net));
                }
            }
        }
        trace.marks = rows
            .iter()
            .filter(|row| matches!(row.kind.as_str(), "candidate" | "position"))
            .filter(|row| row.at_us >= since && row.at_us <= newest)
            .filter_map(|row| {
                Some(Mark {
                    minutes: minutes(row.at_us, newest),
                    mid: mid_of(&row.detail)?,
                    fusion: row.source == "fusion",
                    short: row.side == "short",
                    verdict: row.verdict.clone(),
                    position: row.kind == "position",
                })
            })
            .collect();
        let last = trace.price.last().map(|(_, price)| *price);
        trace.trips = crate::decision_trips::trips(rows, since, newest, last);
        trace
    }
}

#[cfg(test)]
#[path = "decision_trace_spec.rs"]
mod spec;
