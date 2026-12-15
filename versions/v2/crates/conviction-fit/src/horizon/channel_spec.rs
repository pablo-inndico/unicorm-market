use super::super::Minute;
use super::{Channel, PARTS, RANGES, channels, outcome};

fn at(i: usize, log: f64) -> Minute {
    let p = 100.0 * log.exp();
    Minute {
        open_ms: i as u64 * 60_000,
        open: p,
        high: p,
        low: p,
        close: p,
        quote: 1.0,
        buy_share: 0.5,
    }
}

/// A rising channel: one basis point a minute, ten up and down by turns.
fn rising(n: usize) -> Vec<Minute> {
    (0..n)
        .map(|i| {
            let side = if i % 2 == 0 { 1.0 } else { -1.0 };
            at(i, 0.0001 * i as f64 + 0.001 * side)
        })
        .collect()
}

#[test]
fn the_line_the_slope_and_the_width_are_those_drawn() {
    let m = rising(400);
    let c = channels(&m)[399][2];
    assert!((f64::from(c.slope) - 0.0001).abs() < 1e-6);
    assert!((f64::from(c.sd) - 0.001).abs() < 1e-5);
    // The last close is one deviation below its line: half the way down.
    assert!((c.place() + 0.5).abs() < 0.02);
    assert!((c.edge(1.0, 10) - (0.001 + 0.002 + 0.001)).abs() < 5e-5);
}

#[test]
fn a_channel_uses_only_its_own_past() {
    let mut m = rising(400);
    let before = channels(&m)[300];
    for x in &mut m[301..] {
        *x = at(0, 1.0);
    }
    assert_eq!(before, channels(&m)[300]);
}

#[test]
fn a_bet_pays_the_first_edge_it_reaches() {
    let mut m: Vec<Minute> = (0..2_000).map(|i| at(i, 0.0)).collect();
    let flat = Channel {
        center: 0.001,
        slope: 0.0,
        sd: 0.001,
    };
    let c = vec![[flat; RANGES.len()]; 2_000];
    // Upper edge at 30 bps, lower at -10; the usual hour is 77 bps.
    m[5] = at(5, 0.004);
    m[6] = at(6, -0.004);
    let o = outcome(&m, &[0.001; 2_000], &c, 0).unwrap();
    let hour = &o[2 * PARTS..3 * PARTS];
    let usual = 0.001 * 60f64.sqrt();
    assert_eq!((hour[0], hour[2]), (1.0, 0.0));
    assert!((hour[1] - 0.003 / usual).abs() < 1e-5);
    assert!((hour[3] + 0.003 / usual).abs() < 1e-5);
}
