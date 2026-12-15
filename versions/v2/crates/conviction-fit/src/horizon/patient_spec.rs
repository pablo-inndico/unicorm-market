use super::super::channel::{Channel, PARTS, RANGES};
use super::super::forecast::Forecast;
use super::super::hypothesis::{Board, Score};
use super::super::{Minute, WINDOWS};
use super::{PatientKeys, arrival, patient, seen};

const N: usize = 600;
const WIDE: usize = RANGES.len() * PARTS;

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

fn silent() -> Forecast {
    Forecast {
        first: 0,
        width: WIDE,
        cells: vec![0.0; N * WIDE],
        lambdas: vec![],
        levels: vec![vec![0.0; WIDE]],
    }
}

fn say(bets: &mut Forecast, (from, to): (usize, usize), index: usize, payoff: f32) {
    for t in from..to {
        bets.cells[t * WIDE + index * PARTS + 1] = payoff;
        bets.cells[t * WIDE + index * PARTS + 3] = -payoff;
    }
}

/// One-hour bets on channels 40 bps wide each way, opened at minute 1.
fn run(m: &[Minute], scaled: &Forecast, doubt: Option<f64>, stretch: usize) -> super::Lived {
    roomy(m, scaled, doubt, stretch, 0.0)
}

fn roomy(
    m: &[Minute],
    scaled: &Forecast,
    doubt: Option<f64>,
    stretch: usize,
    room: f64,
) -> super::Lived {
    let mut bets = silent();
    say(&mut bets, (0, 1), 2, 0.5);
    let channel = Channel {
        center: 0.0,
        slope: 0.0,
        sd: 0.002,
    };
    let board = Board {
        minutes: m,
        volatility: &[0.001; N],
        funding: &[0.0; N],
        channels: &[[channel; RANGES.len()]; N],
        bets: &bets,
        fee_bps: 5.0,
    };
    let keys = PatientKeys {
        enter: 1.0,
        score: Score::Time,
        doubt,
        stretch,
        room,
    };
    patient(&board, scaled, (0, N), keys, 0).remove(0)
}

#[test]
fn a_short_range_against_does_not_close_an_hour() {
    let mut s = silent();
    // Ten and thirty minutes turn against it at once.
    say(&mut s, (1, N), 0, -2.0);
    let held = run(&flat(), &s, Some(0.0001), 1);
    assert_eq!((held.trade.how, held.trade.closed), ("time", 61));
    // Its own hour turning closes it, at its next look.
    say(&mut s, (15, N), 2, -2.0);
    let held = run(&flat(), &s, Some(0.0001), 1);
    assert_eq!((held.trade.how, held.trade.closed), ("turned", 21));
}

#[test]
fn the_point_stays_and_the_time_stretches() {
    let mut m = flat();
    m[100].high = 100.5;
    assert_eq!(run(&m, &silent(), None, 1).trade.how, "time");
    let late = run(&m, &silent(), None, 2).trade;
    assert_eq!((late.how, late.closed), ("target", 100));
    assert!((late.gross_bps - 40.1).abs() < 0.1);
}

#[test]
fn a_plan_sees_only_windows_of_its_scale() {
    let width = WINDOWS.len() * 5 + 4 + RANGES.len() * 4;
    let hour = seen(width, 60);
    assert!(!hour.contains(&0) && !hour.contains(&10));
    assert!(hour.contains(&15) && hour.contains(&(WINDOWS.len() * 5)));
    assert_eq!(seen(width, 10).len(), width - 5);
}

#[test]
fn the_arrival_counts_the_fall_before_it() {
    let mut m = flat();
    m[30].low = 99.0;
    m[90].high = 100.6;
    let bet = super::Bet {
        index: 2,
        side: 1.0,
        reward: 50.0,
        risk: 50.0,
        chance: 0.5,
        value: 0.0,
        usual: 1.0,
    };
    let (when, against) = arrival(&m, 0, &bet, 4);
    assert!((when.unwrap() - 1.5).abs() < 1e-9 && (against - 2.0).abs() < 1e-6);
    assert_eq!(arrival(&m, 0, &bet, 1).0, None);
}

#[test]
fn the_stop_leaves_room_for_the_way() {
    let mut m = flat();
    // 50 bps down: past the edge, inside the 77 of a usual hour.
    m[10].low = 99.5;
    assert_eq!(run(&m, &silent(), None, 1).trade.how, "stop");
    let held = roomy(&m, &silent(), None, 1, 1.0);
    assert_eq!(held.trade.how, "time");
}
