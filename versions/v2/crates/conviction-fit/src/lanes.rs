//! The lanes replayed together and their report: every rule with its
//! result on the days that choose and on the days that judge, then one
//! table row per position for each.
use crate::policy::{Policy, Take};
use crate::position::Closed;
use crate::replay::Lane;
use crate::report::section;
use crate::rows::day_of;
use crate::timed::Timed;
use crate::trend::Gate;

/// The lanes of `V2_LANES=timed`: the entries of the averaged signal,
/// free or on the trend's side, left to the manager or to a plan.
#[must_use]
pub fn timed() -> Vec<Lane> {
    let mut lanes = Vec::new();
    for fitted in [false, true] {
        for gate in [Gate::None, Gate::Side] {
            let lane = || {
                let average = Policy::Fixed {
                    tau_us: 120_000_000,
                };
                Lane::new(fitted, average, Take::Never, None).gated(gate)
            };
            lanes.push(lane());
            for minutes in [10, 20, 30, 60, 120, 240] {
                for target in [false, true] {
                    lanes.push(lane().timed(Timed {
                        span_us: minutes * 60_000_000,
                        target,
                    }));
                }
            }
        }
    }
    lanes
}

/// Every rule compared, declared before the replay: the live rule, then
/// each averaging and cut free, with the trend's side, held by the trend,
/// and entered on a bounce against it.
#[must_use]
pub fn all() -> Vec<Lane> {
    let mut lanes = vec![Lane::new(false, Policy::Raw, Take::Never, None)];
    let holds = [
        Policy::Fixed {
            tau_us: 120_000_000,
        },
        Policy::Volatility { m: 1.0 },
    ];
    for fitted in [false, true] {
        for policy in holds {
            for gate in [Gate::None, Gate::Side, Gate::Hold, Gate::Bounce] {
                for cut in [None, Some(1.0), Some(2.0), Some(4.0)] {
                    lanes.push(Lane::new(fitted, policy, Take::Never, cut).gated(gate));
                }
            }
        }
    }
    lanes
}

fn totals(closed: &[&Closed]) -> (usize, usize, f64, f64, f64) {
    closed.iter().fold((0, 0, 0.0, 0.0, 0.0), |t, p| {
        (
            t.0 + 1,
            t.1 + usize::from(p.net() > 0.0),
            t.2 + p.gross,
            t.3 + p.fees,
            t.4 + p.net(),
        )
    })
}

fn median_minutes(closed: &[Closed]) -> f64 {
    let mut held: Vec<f64> = closed
        .iter()
        .map(|p| (p.closed_us - p.opened_us) as f64 / 6e7)
        .collect();
    held.sort_by(f64::total_cmp);
    held.get(held.len() / 2).copied().unwrap_or(0.0)
}

/// The markdown report; days up to `choice_last` choose, later days judge.
#[must_use]
pub fn report(lanes: &[Lane], choice_last: i64) -> String {
    let mut text = String::from(
        "# Active replay: rules for the conviction, chosen on 12-11..12-12, judged on 12-13..12-14\n\nLive keys (cap 500, step 25, band 0.4, exit 1x median, 2 h day minimum, Risk role and room gate), taker 5 bps per change; spread and stale-book vetoes not replayed; records lack the level map, range and stretch. Fitted lanes trade only days with a model trained on earlier days (12-12 on).\n\n| Rule | Median hold min | Choose: positions | Choose: net $ | Judge: positions | Judge: wins | Judge: gross $ | Judge: fees $ | Judge: net $ |\n|---|---|---|---|---|---|---|---|---|\n",
    );
    let mut best: Option<(f64, String)> = None;
    for lane in lanes {
        let closed = &lane.tracker.closed;
        let choose: Vec<&Closed> = closed
            .iter()
            .filter(|p| day_of(p.opened_us) <= choice_last)
            .collect();
        let judge: Vec<&Closed> = closed
            .iter()
            .filter(|p| day_of(p.opened_us) > choice_last)
            .collect();
        let (c, j) = (totals(&choose), totals(&judge));
        text.push_str(&format!(
            "| {} | {:.1} | {} | {:+.2} | {} | {} | {:+.2} | {:.2} | {:+.2} |\n",
            lane.name(),
            median_minutes(closed),
            c.0,
            c.4,
            j.0,
            j.1,
            j.2,
            j.3,
            j.4
        ));
        if c.0 > 0 && best.as_ref().is_none_or(|(net, _)| c.4 > *net) {
            best = Some((c.4, lane.name()));
        }
    }
    if let Some((net, name)) = best {
        text.push_str(&format!("\nChosen on 12-11..12-12 (best net there, {net:+.2} $): **{name}**. Its judge columns are the out-of-sample result.\n\n"));
    }
    for lane in lanes {
        text.push_str(&section(&lane.name(), &lane.tracker.closed));
        text.push('\n');
    }
    text
}
