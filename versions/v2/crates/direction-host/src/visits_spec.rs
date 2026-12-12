//! A band holds when the price leaves by where it came after absorbing
//! flow, and breaks when the price trades through it; alike both ways.
use super::{Outcome, Visits};

fn visits() -> Visits {
    Visits::new(100.0, 16)
}

/// Feeds `(band, buyer, quote)` prints and gathers every outcome.
fn run(prints: &[(i64, bool, f64)]) -> Vec<Outcome> {
    let mut visits = visits();
    let outcomes = prints
        .iter()
        .flat_map(|(band, buyer, quote)| visits.trade(*band, *buyer, *quote));
    outcomes.collect()
}

#[test]
fn a_visit_that_absorbs_flow_and_turns_back_held_the_band() {
    // Up from 4 into 5, buyers push 60 + 50 into it, back to 4.
    let held = run(&[
        (4, true, 1.0),
        (5, true, 60.0),
        (5, false, 500.0),
        (5, true, 50.0),
        (4, false, 1.0),
    ]);
    assert_eq!(
        held,
        [Outcome::Held {
            band: 5,
            absorbed: 110.0
        }]
    );
    // With less than the threshold pushed in, the band was not tested.
    assert_eq!(run(&[(4, true, 1.0), (5, true, 99.0), (4, false, 1.0)]), []);
    // The first band seen has no side it was entered from.
    assert_eq!(run(&[(5, true, 500.0), (4, false, 1.0)]), []);
}

#[test]
fn a_visit_that_leaves_by_the_far_side_broke_the_band_and_so_did_a_jump_over_it() {
    assert_eq!(
        run(&[(4, true, 1.0), (5, true, 500.0), (6, true, 1.0)]),
        [Outcome::Broken { band: 5 }]
    );
    // From 6 straight to 9: 6 was entered upwards and left upwards, 7
    // and 8 were jumped over.
    assert_eq!(
        run(&[(5, true, 1.0), (6, true, 1.0), (9, true, 1.0)]),
        [6, 7, 8].map(|band| Outcome::Broken { band })
    );
    // A jump counts at most `reach` bands.
    let far = run(&[(0, true, 1.0), (1, true, 1.0), (1_000_000, true, 1.0)]);
    assert_eq!(far.len(), 1 + 16);
}

#[test]
fn floors_are_read_like_ceilings() {
    let mirror = |prints: &[(i64, bool, f64)]| -> Vec<(i64, bool, f64)> {
        prints
            .iter()
            .map(|(band, buyer, quote)| (-band, !buyer, *quote))
            .collect()
    };
    let flip = |outcome: Outcome| match outcome {
        Outcome::Held { band, absorbed } => Outcome::Held {
            band: -band,
            absorbed,
        },
        Outcome::Broken { band } => Outcome::Broken { band: -band },
    };
    let up = [
        (4, true, 1.0),
        (5, true, 150.0),
        (4, false, 1.0),
        (5, true, 1.0),
        (6, true, 1.0),
        (8, true, 1.0),
    ];
    let down: Vec<Outcome> = run(&mirror(&up)).into_iter().map(flip).collect();
    assert_eq!(run(&up), down);
    assert_eq!(run(&up).len(), 4);
    assert_eq!(run(&up), run(&up));
}
