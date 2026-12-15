use super::{Gate, Trend, TrendReading};
use crate::zones::Candle;

const MINUTE: u64 = 60_000_000;

/// Two days falling one basis point a minute, with a small noise, then a
/// five-minute bounce.
fn falling_with_bounce() -> (Vec<Candle>, u64, f64) {
    let mut price: f64 = 100.0;
    let mut out = Vec::new();
    for i in 0..2_880u64 {
        let noise = if i % 2 == 0 { 2e-4 } else { -2e-4 };
        price *= 1.0 + if i < 2_875 { -1e-4 + noise } else { 6e-4 };
        out.push(Candle {
            open_us: i * MINUTE,
            low: price,
            high: price,
            close: price,
            quote: 1.0,
            buy_share: 0.5,
        });
    }
    (out, 2_880 * MINUTE, price)
}

#[test]
fn a_small_bounce_does_not_turn_the_larger_trend() {
    let (candles, now, price) = falling_with_bounce();
    let read = Trend::new(candles).read(now, price).unwrap();
    assert!(read.trend < -0.5, "{read:?}");
    assert!(read.bounce > 0.0, "{read:?}");
}

#[test]
fn a_candle_counts_only_once_closed_and_after_a_day() {
    let (candles, now, price) = falling_with_bounce();
    let mut trend = Trend::new(candles);
    assert!(trend.read(now / 4, price).is_none());
    trend.read(now - 1, price);
    assert_eq!(trend.next, 2_879);
}

#[test]
fn the_gate_takes_the_side_of_the_trend_and_holds_through_a_bounce() {
    let down = |bounce| {
        Some(TrendReading {
            trend: -1.0,
            bounce,
        })
    };
    assert!(Gate::Side.lets(None, -1.0, down(0.5)));
    assert!(!Gate::Side.lets(None, 1.0, down(0.5)));
    assert!(Gate::Bounce.lets(None, -1.0, down(0.5)));
    assert!(!Gate::Bounce.lets(None, -1.0, down(-0.5)));
    // An open short: a signal that turns up closes it only under `Side`.
    assert!(Gate::Side.lets(Some(-1.0), 1.0, down(0.5)));
    assert!(!Gate::Hold.lets(Some(-1.0), 1.0, down(0.5)));
    assert!(!Gate::Hold.ends(Some(-1.0), down(0.5)));
    assert!(Gate::Hold.ends(Some(1.0), down(0.5)));
    assert!(Gate::None.lets(None, 1.0, None) && !Gate::Side.lets(None, 1.0, None));
}
