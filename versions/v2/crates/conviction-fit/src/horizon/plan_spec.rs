use super::super::forecast::Forecast;
use super::super::windows::{COUNT, read};
use super::super::{HORIZONS, Minute};
use super::{Keys, run};

fn minute(i: usize, open: f64, high: f64, low: f64, close: f64) -> Minute {
    Minute {
        open_ms: i as u64 * 60_000,
        open,
        high,
        low,
        close,
        quote: 1.0,
        buy_share: 0.5,
    }
}

fn flat(n: usize) -> Vec<Minute> {
    (0..n)
        .map(|i| minute(i, 100.0, 100.0, 100.0, 100.0))
        .collect()
}

/// A long forecast of `strength` at 60 minutes on the first minute only.
fn once(n: usize, strength: f32) -> Forecast {
    let mut cells = vec![0.0; HORIZONS.len() * n];
    cells[3] = strength;
    Forecast {
        first: 0,
        width: HORIZONS.len(),
        cells,
        lambdas: vec![],
        levels: vec![],
    }
}

const KEYS: Keys = Keys {
    enter: 1.0,
    target: Some(1.0),
    stop: Some(1.0),
    void: Some(1.0),
};

#[test]
fn a_position_waits_its_hour_then_closes_on_time_paying_costs() {
    let m = flat(200);
    let mut funding = vec![0.0; 200];
    funding[30] = 0.0001;
    // s = 10 bps: the usual hour is 77 bps; 0.5 of it passes 10 bps.
    let t = run(
        &m,
        &[0.001; 200],
        &funding,
        &once(200, 0.5),
        (0, 200),
        KEYS,
        5.0,
    );
    assert_eq!(t.len(), 1);
    assert_eq!(
        (t[0].opened, t[0].closed, t[0].horizon, t[0].how),
        (1, 62, 60, "time")
    );
    assert!((t[0].net_bps() + 11.0).abs() < 1e-9);
}

#[test]
fn the_stop_goes_before_the_target_in_a_minute_that_touches_both() {
    let mut m = flat(50);
    m[5] = minute(5, 100.0, 102.0, 98.0, 100.0);
    let t = run(
        &m,
        &[0.001; 50],
        &[0.0; 50],
        &once(50, 0.5),
        (0, 50),
        KEYS,
        5.0,
    );
    assert_eq!(t[0].how, "stop");
    assert!(t[0].gross_bps < -70.0);
    m[5].low = 100.0;
    let t = run(
        &m,
        &[0.001; 50],
        &[0.0; 50],
        &once(50, 0.5),
        (0, 50),
        KEYS,
        5.0,
    );
    assert_eq!(t[0].how, "target");
}

#[test]
fn an_idea_that_turns_is_void_and_a_weak_one_never_opens() {
    let m = flat(100);
    let mut f = once(100, 0.5);
    f.cells[10 * HORIZONS.len()..11 * HORIZONS.len()].fill(-0.5);
    let t = run(&m, &[0.001; 100], &[0.0; 100], &f, (0, 100), KEYS, 5.0);
    assert_eq!((t[0].how, t[0].closed), ("void", 11));
    let none = run(
        &m,
        &[0.001; 100],
        &[0.0; 100],
        &once(100, 0.1),
        (0, 100),
        KEYS,
        5.0,
    );
    assert!(none.is_empty());
}

#[test]
fn a_reading_never_uses_a_later_minute() {
    let mut m: Vec<Minute> = (0..3_000)
        .map(|i| {
            let p = 100.0 + (i as f64 / 37.0).sin();
            minute(i, p, p + 0.1, p - 0.1, p)
        })
        .collect();
    let before = read(&m).cells[2_000 * COUNT..2_001 * COUNT].to_vec();
    for x in &mut m[2_001..] {
        *x = minute(0, 500.0, 600.0, 400.0, 500.0);
    }
    assert_eq!(before, read(&m).row(2_000));
}
