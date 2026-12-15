use super::super::Minute;
use super::super::channel::{Channel, PARTS, RANGES};
use super::super::forecast::Forecast;
use super::{BetKeys, Board, Score, bet};

const N: usize = 500;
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

/// Channels centred on the price, half as wide again at each range.
fn drawn() -> [Channel; RANGES.len()] {
    let mut sd = 0.001;
    RANGES.map(|_| {
        sd *= 1.5;
        Channel {
            center: 0.0,
            slope: 0.0,
            sd,
        }
    })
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

/// States a payoff for a long on `index`, and its loss for a short.
fn say(bets: &mut Forecast, (from, to): (usize, usize), index: usize, payoff: f32) {
    for t in from..to {
        bets.cells[t * WIDE + index * PARTS + 1] = payoff;
        bets.cells[t * WIDE + index * PARTS + 3] = -payoff;
    }
}

fn run(m: &[Minute], bets: &Forecast, replan: bool) -> Vec<super::Lived> {
    let board = Board {
        minutes: m,
        volatility: &[0.001; N],
        funding: &[0.0; N],
        channels: &[drawn(); N],
        bets,
        fee_bps: 5.0,
    };
    let keys = BetKeys {
        enter: 1.0,
        score: Score::Time,
        replan,
        stops: false,
        patience: 0.0,
    };
    bet(&board, (0, N), keys, 0)
}

#[test]
fn a_better_shorter_bet_brings_the_target_nearer() {
    let mut m = flat();
    // The hour's edge is 67 bps up, the half hour's 45.
    m[40].high = 100.5;
    let mut b = silent();
    say(&mut b, (0, 20), 2, 0.5);
    say(&mut b, (20, N), 1, 0.9);
    let fixed = run(&m, &b, false);
    assert_eq!((fixed[0].trade.horizon, fixed[0].trade.how), (60, "time"));
    let t = run(&m, &b, true);
    let spans: Vec<usize> = t[0].plans.iter().map(|p| p.1).collect();
    assert_eq!(spans, [60, 30]);
    assert_eq!((t[0].trade.how, t[0].trade.closed), ("target", 40));
    assert!((t[0].trade.gross_bps - 45.1).abs() < 0.2);
}

#[test]
fn the_other_edge_is_the_stop_and_a_bet_against_closes() {
    let mut m = flat();
    m[10].low = 99.0;
    let mut b = silent();
    say(&mut b, (0, 60), 2, 0.5);
    let t = run(&m, &b, true);
    assert_eq!(t[0].trade.how, "stop");
    assert!((t[0].trade.gross_bps + 67.3).abs() < 0.3);
    let mut b = silent();
    say(&mut b, (0, 30), 2, 0.5);
    for index in 0..RANGES.len() {
        say(&mut b, (30, N), index, -0.1);
    }
    let t = run(&flat(), &b, true);
    assert_eq!((t[0].trade.how, t[0].trade.closed), ("turned", 31));
}
