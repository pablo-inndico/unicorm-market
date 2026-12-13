//! All three marks refuse the side; any two keep it.
use v2_entry_signals::Direction;

use super::{Spent, sigma, spent};
use crate::fixtures::settings;
use crate::plain::PressureRow;
use crate::{Call, NoCall};

const LONG: Call = Call::Side {
    direction: Direction::Up,
    strength: 0.8,
};

fn pulled(from: i64) -> Option<PressureRow> {
    Some(PressureRow {
        low_price: 100.0,
        high_price: 100.05,
        from,
        elapsed_us: 5_000_000,
        pushed_quote: 400_000.0,
        push_rate: 80_000.0,
        depth_quote: Some(50_000.0),
        refill_ratio: Some(-2.0),
    })
}

#[test]
fn a_stretched_squeeze_into_an_empty_book_refuses_the_long() {
    let on = settings("exhaustion.brake = true");
    let squeeze = Spent {
        stretch: Some(9.6),
        forced: Some(1.0),
    };
    assert_eq!(
        spent(LONG, squeeze, None, None, &on),
        Call::NoTrade(NoCall::MoveSpent)
    );
    // A band ahead whose orders are pulled counts as nothing ahead.
    assert_eq!(
        spent(LONG, squeeze, None, pulled(1), &on),
        Call::NoTrade(NoCall::MoveSpent)
    );
    // Any one mark missing keeps the side.
    let calm = Spent {
        stretch: Some(2.0),
        ..squeeze
    };
    let unforced = Spent {
        forced: Some(0.1),
        ..squeeze
    };
    assert_eq!(spent(LONG, calm, None, None, &on), LONG);
    assert_eq!(spent(LONG, unforced, None, None, &on), LONG);
    // The other side is not braked by a move up; off keeps everything.
    let short = Call::Side {
        direction: Direction::Down,
        strength: 0.8,
    };
    assert_eq!(spent(short, squeeze, None, None, &on), short);
    assert_eq!(spent(LONG, squeeze, None, None, &settings("")), LONG);
}

#[test]
fn sigma_scales_one_step_returns_to_the_window() {
    // Returns alternate +1 and -1 bps: sample sd about 1, over 60 steps sqrt(60).
    let mut mids = vec![100.0];
    for step in 0..200 {
        let last = *mids.last().unwrap();
        let sign = if step % 2 == 0 { 1.0 } else { -1.0 };
        mids.push(last * (sign / 10_000.0_f64).exp());
    }
    let s = sigma(&mids, 60).unwrap();
    assert!((s - 60.0_f64.sqrt()).abs() < 0.05, "{s}");
    assert_eq!(sigma(&[100.0, 100.0, 100.0], 60), None, "flat has no scale");
    assert_eq!(sigma(&[100.0], 60), None);
}
