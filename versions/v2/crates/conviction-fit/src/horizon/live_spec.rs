use super::super::Minute;
use super::super::curve::{PARTS, SPANS, outcome};
use super::super::forecast::Forecast;
use super::{LiveKeys, Market, Stop, live};

const N: usize = 1_600;
const WIDTH: usize = SPANS.len() * PARTS;

fn flat() -> Vec<Minute> {
    (0..N)
        .map(|i| Minute {
            open_ms: i as u64 * 60_000,
            open: 100.0,
            high: 100.0,
            low: 100.0,
            close: 100.0,
            quote: 1.0,
            buy_share: 0.5,
        })
        .collect()
}

/// Sets the payoff of horizon `index` for minutes `from..to`.
fn say(curves: &mut Forecast, (from, to): (usize, usize), index: usize, payoff: f32) {
    for t in from..to {
        curves.cells[t * WIDTH + index * PARTS + 2] = payoff;
    }
}

fn silent() -> Forecast {
    Forecast {
        first: 0,
        width: WIDTH,
        cells: vec![0.0; N * WIDTH],
        lambdas: vec![],
        levels: vec![],
    }
}

fn keys(stop: Stop) -> LiveKeys {
    LiveKeys {
        enter: 1.0,
        power: 0.5,
        stop,
        patience: 0.0,
        replan: true,
    }
}

fn run(minutes: &[Minute], curves: &Forecast, stop: Stop) -> Vec<super::Lived> {
    let market = Market {
        minutes,
        volatility: &[0.001; N],
        funding: &[0.0; N],
        curves,
        shift: 0,
        fee_bps: 5.0,
    };
    live(&market, (0, N), keys(stop), None)
}

#[test]
fn a_fall_inside_the_plan_holds_and_a_better_shorter_plan_replaces_it() {
    let mut m = flat();
    // 240 minutes at 10 bps a minute: a width of 155 bps.
    m[50].low = 99.0;
    let mut c = silent();
    say(&mut c, (0, 100), 5, 0.5);
    say(&mut c, (100, 200), 3, 0.9);
    let t = run(&m, &c, Stop::Entry);
    assert_eq!(t.len(), 1);
    assert_eq!((t[0].trade.opened, t[0].trade.horizon), (1, 240));
    let spans: Vec<usize> = t[0].plans.iter().map(|p| p.1).collect();
    assert_eq!(spans, [240, 60]);
    // At minute 200 no horizon expects anything more.
    assert_eq!((t[0].trade.how, t[0].trade.closed), ("turned", 201));
}

#[test]
fn the_stop_is_as_wide_as_the_plan_and_the_guard_keeps_a_gain() {
    let mut c = silent();
    say(&mut c, (0, 400), 5, 0.5);
    let mut m = flat();
    m[50].low = 98.0;
    let t = run(&m, &c, Stop::Entry);
    assert_eq!(t[0].trade.how, "stop");
    assert!((t[0].trade.gross_bps + 154.9).abs() < 0.1);
    let mut m = flat();
    m[50].high = 103.0;
    for x in &mut m[51..60] {
        (x.open, x.high, x.low, x.close) = (102.0, 102.0, 102.0, 102.0);
    }
    m[60].open = 102.0;
    assert_eq!(run(&m, &c, Stop::Entry)[0].trade.how, "turned");
    let guarded = run(&m, &c, Stop::Guard);
    assert_eq!(guarded[0].trade.how, "stop");
    assert!(guarded[0].trade.gross_bps > 100.0);
}

#[test]
fn the_outcome_is_the_first_side_reached() {
    let mut m = flat();
    m[3].high = 101.0;
    m[7].low = 99.0;
    let o = outcome(&m, &[0.001; N], 0).unwrap();
    assert_eq!(&o[..3], &[1.0, 0.0, 1.0]);
    // A 60-minute move is 77 bps, still up first; four hours is neither.
    assert_eq!(&o[9..12], &[1.0, 0.0, 1.0]);
    assert_eq!(&o[15..18], &[0.0, 0.0, 0.0]);
    assert!(outcome(&m, &[0.001; N], N - 100).is_none());
}

#[test]
fn without_replanning_the_first_plan_runs_its_time() {
    let mut c = silent();
    say(&mut c, (0, 10), 3, 0.9);
    let market = Market {
        minutes: &flat(),
        volatility: &[0.001; N],
        funding: &[0.0; N],
        curves: &c,
        shift: 0,
        fee_bps: 5.0,
    };
    let fixed = LiveKeys {
        replan: false,
        ..keys(Stop::Entry)
    };
    let t = live(&market, (0, N), fixed, Some(&[(5, 1.0)]));
    assert_eq!((t.len(), t[0].trade.opened), (1, 6));
    assert_eq!((t[0].trade.closed, t[0].trade.how), (66, "time"));
}
