//! A tested visit is read once, at its last reading, and its outcome is
//! the first edge the price moves 3 bps past.
use v2_direction_host::{LiveRow, LogRecord, PressureRow, ZoneRow};

use super::{touch_section, touches};

const S: u64 = 1_000_000;

fn pressure(elapsed_us: u64, refill_ratio: Option<f64>) -> PressureRow {
    PressureRow {
        low_price: 100.0,
        high_price: 100.05,
        from: 1,
        elapsed_us,
        pushed_quote: 60_000.0,
        push_rate: 10_000.0,
        depth_quote: Some(50_000.0),
        refill_ratio,
    }
}

fn record(at_us: u64, mid: f64, pressure: Option<PressureRow>) -> LogRecord {
    LogRecord {
        instant_us: at_us,
        settings_fingerprint: 1,
        reference_price: Some(mid),
        side: None,
        strength: None,
        reason: String::new(),
        ceiling: None,
        floor: None,
        live: LiveRow::default(),
        pieces: vec![],
        skipped: vec![],
        pressure,
    }
}

#[test]
fn a_hot_ceiling_that_absorbed_and_turned_the_price_back_is_one_rejected_touch() {
    let mut before = record(9 * S, 99.99, None);
    before.ceiling = Some(ZoneRow {
        distance_bps: 1.0,
        strength: 1.0,
        held: 3,
        broken: 0,
        absorbed_quote: 0.0,
        depth_ratio: 1.0,
        refill_share: Some(0.9),
    });
    let records = [
        before,
        record(10 * S, 100.01, Some(pressure(0, None))),
        record(11 * S, 100.02, Some(pressure(S, Some(0.7)))),
        record(12 * S, 100.02, Some(pressure(2 * S, Some(1.2)))),
        record(13 * S, 99.98, None),
        // 3 bps below the near edge of 100.00 is below 99.97.
        record(14 * S, 99.96, None),
        record(15 * S, 100.2, None),
    ];
    let found = touches(&records);
    assert_eq!(found.len(), 1);
    let touch = found[0];
    assert_eq!(touch.at_us, 10 * S);
    assert_eq!(
        touch.pressure.refill_ratio,
        Some(1.2),
        "the last reading of the visit"
    );
    assert_eq!(touch.hot, Some(Some(0.9)));
    assert_eq!(touch.rejected, Some(true));
    let text = touch_section(&records);
    assert!(text.contains("refill ratio >= 1 (absorbs)"), "{text}");
}

#[test]
fn a_drained_band_traded_through_broke_and_an_untested_visit_is_not_counted() {
    let records = [
        record(10 * S, 100.01, Some(pressure(0, None))),
        record(11 * S, 100.04, Some(pressure(S, Some(0.1)))),
        // 3 bps above the far edge of 100.05 is above 100.08.
        record(12 * S, 100.09, None),
        record(
            13 * S,
            100.01,
            Some(PressureRow {
                from: -1,
                ..pressure(0, None)
            }),
        ),
        record(14 * S, 99.0, None),
    ];
    let found = touches(&records);
    assert_eq!(found.len(), 1, "the visit from above was never tested");
    assert_eq!((found[0].rejected, found[0].hot), (Some(false), None));
    let late = [
        record(10 * S, 100.01, Some(pressure(0, Some(1.0)))),
        record(400 * S, 90.0, None),
    ];
    assert_eq!(
        touches(&late)[0].rejected,
        None,
        "nothing decided within five minutes"
    );
}
