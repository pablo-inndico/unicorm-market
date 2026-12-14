//! A visit reads how fast aggressors push into a band and how much of
//! what they take is put back; alike above and below.
use super::{Ended, Pressures};

const S: u64 = 1_000_000;

fn entered_from_below() -> Pressures {
    let mut pressures = Pressures::new(100.0);
    assert_eq!(pressures.trade(0, 4, true, 1.0), None);
    let ended = pressures.trade(10 * S, 5, true, 0.0);
    assert_eq!(
        ended,
        Some(Ended {
            band: 4,
            replaced: None
        }),
        "4 was never entered from a side"
    );
    assert_eq!(
        pressures.wanted(),
        Some((5, 1)),
        "buyers hit the asks of band 5"
    );
    pressures
}

#[test]
fn a_band_refilled_as_fast_as_it_is_hit_reads_a_ratio_of_one() {
    let mut pressures = entered_from_below();
    pressures.depth(1_000.0);
    pressures.trade(12 * S, 5, true, 300.0);
    pressures.trade(13 * S, 5, false, 999.0); // a seller does not push up
    pressures.trade(14 * S, 5, true, 200.0);
    pressures.depth(1_000.0); // 500 taken, the asks are where they were
    let reading = pressures.reading(15 * S).expect("a visit from below");
    assert_eq!((reading.band, reading.from), (5, 1));
    assert_eq!(reading.pushed_quote, 500.0);
    assert_eq!(reading.elapsed_us, 5 * S);
    assert_eq!(reading.push_rate, 100.0, "500 quote in 5 seconds");
    assert_eq!(reading.refill_ratio, Some(1.0));
    // Back to 4: the visit held and every hit was replaced.
    let ended = pressures.trade(16 * S, 4, false, 1.0);
    assert_eq!(
        ended,
        Some(Ended {
            band: 5,
            replaced: Some(1.0)
        })
    );
}

#[test]
fn a_draining_band_reads_zero_and_pulled_orders_read_below_zero() {
    let mut pressures = entered_from_below();
    pressures.depth(1_000.0);
    pressures.trade(11 * S, 5, true, 400.0);
    pressures.depth(600.0);
    assert_eq!(pressures.reading(12 * S).unwrap().refill_ratio, Some(0.0));
    pressures.depth(200.0); // 400 more pulled without a trade
    assert_eq!(pressures.reading(12 * S).unwrap().refill_ratio, Some(-1.0));
    // Kept as a share in [0, 1].
    let ended = pressures.trade(13 * S, 6, true, 1.0);
    assert_eq!(
        ended,
        Some(Ended {
            band: 5,
            replaced: Some(0.0)
        })
    );
}

#[test]
fn a_band_that_grows_while_hit_reads_above_one_and_keeps_a_share_of_one() {
    let mut pressures = entered_from_below();
    pressures.depth(1_000.0);
    pressures.trade(11 * S, 5, true, 200.0);
    pressures.depth(1_400.0);
    assert_eq!(pressures.reading(12 * S).unwrap().refill_ratio, Some(3.0));
    assert_eq!(
        pressures.trade(13 * S, 4, false, 1.0).unwrap().replaced,
        Some(1.0)
    );
}

#[test]
fn no_ratio_below_the_test_threshold_without_depth_or_after_a_gap() {
    let mut pressures = entered_from_below();
    pressures.trade(11 * S, 5, true, 99.0);
    assert_eq!(
        pressures.reading(12 * S).unwrap().refill_ratio,
        None,
        "no depth yet"
    );
    pressures.depth(1_000.0);
    assert_eq!(
        pressures.reading(12 * S).unwrap().refill_ratio,
        None,
        "99 is not a test"
    );
    pressures.trade(12 * S, 5, true, 1.0);
    assert_eq!(pressures.reading(12 * S).unwrap().refill_ratio, Some(1.0));
    pressures.interrupt();
    assert_eq!(pressures.reading(12 * S).unwrap().refill_ratio, None);
    assert_eq!(
        pressures.trade(13 * S, 4, false, 1.0).unwrap().replaced,
        None
    );
}

#[test]
fn floors_are_read_like_ceilings() {
    let mut pressures = Pressures::new(100.0);
    pressures.trade(0, 6, false, 1.0);
    pressures.trade(S, 5, false, 0.0);
    assert_eq!(
        pressures.wanted(),
        Some((5, -1)),
        "sellers hit the bids of band 5"
    );
    pressures.depth(1_000.0);
    pressures.trade(2 * S, 5, false, 500.0);
    pressures.trade(3 * S, 5, true, 999.0); // a buyer does not push down
    pressures.depth(1_000.0);
    let reading = pressures.reading(6 * S).unwrap();
    assert_eq!(
        (reading.from, reading.pushed_quote, reading.push_rate),
        (-1, 500.0, 100.0)
    );
    assert_eq!(reading.refill_ratio, Some(1.0));
}
