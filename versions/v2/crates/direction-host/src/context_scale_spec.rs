use super::scale;
use v2_operation_settings::OperationCandidate;

#[test]
fn the_scale_is_the_volatility_ratio_inside_its_bounds() {
    assert_eq!(
        scale(1.0, 2.0, 0.5, 1.2),
        0.5,
        "half as wild: half the windows"
    );
    assert_eq!(scale(0.6, 2.0, 0.5, 1.2), 0.5, "never below the least");
    assert_eq!(scale(3.0, 2.0, 0.5, 1.2), 1.2, "never above the greatest");
    assert_eq!(scale(1.6, 2.0, 0.5, 1.2), 0.8);
    assert_eq!(scale(1.0, 0.0, 0.5, 1.2), 1.0, "no reference: unscaled");
}

#[test]
fn a_scaled_snapshot_keeps_its_identity_and_scales_only_the_context() {
    let snapshot = OperationCandidate::default().accept(3).expect("defaults");
    let scaled = snapshot.with_context_scale(0.5);
    assert_eq!(scaled.fingerprint(), snapshot.fingerprint());
    assert_eq!(scaled.revision(), 3);
    let (base, half) = (&snapshot.direction.ladder, &scaled.direction.ladder);
    assert_eq!(half.context_us(), base.context_us().map(|us| us / 2));
    assert_eq!(half.thesis_us, base.thesis_us);
    assert_eq!(half.risk_us(), base.risk_us());
    assert_eq!(*snapshot.with_context_scale(1.0), **snapshot);
}

/// Four hours of one-minute bars swinging `wild` bps, then the last
/// `calm_minutes` swinging `calm` bps.
fn swinging(wild: f64, calm: f64, calm_minutes: u64) -> (crate::RollingState, u64) {
    let mut candidate = OperationCandidate::default();
    candidate.direction.context_scale.enabled = true;
    let snapshot = candidate.accept(1).expect("valid");
    let mut state = crate::RollingState::new(&snapshot);
    let start = 29_000_000u64;
    for minute in 0..240u64 {
        let swing = if minute >= 240 - calm_minutes {
            calm
        } else {
            wild
        };
        let sign = if minute % 2 == 0 { 1.0 } else { -1.0 };
        let close = 50_000.0 * (1.0 + sign * swing / 10_000.0);
        state.bars.restore(v2_entry_signals::MinuteBar {
            minute: start + minute,
            high: close,
            low: close,
            close,
            traded_quote: 0.0,
            traded_base: 0.0,
        });
    }
    (state, (start + 239) * 60_000_000)
}

#[test]
fn a_market_calmer_than_its_baseline_reads_a_shorter_context() {
    let mut candidate = OperationCandidate::default();
    candidate.direction.context_scale.enabled = true;
    let on = candidate.accept(1).expect("valid");
    let (state, now) = swinging(20.0, 5.0, 40);
    assert_eq!(super::context_scale(&state, now, &on), 0.5);
    let (state, now) = swinging(10.0, 10.0, 40);
    assert!((super::context_scale(&state, now, &on) - 1.0).abs() < 0.05);
    let off = OperationCandidate::default().accept(1).expect("valid");
    let (state, now) = swinging(20.0, 5.0, 40);
    assert_eq!(super::context_scale(&state, now, &off), 1.0, "off");
}

#[test]
fn the_thesis_is_scaled_too_when_its_key_is_on() {
    let mut candidate = OperationCandidate::default();
    candidate.direction.context_scale.thesis = true;
    let snapshot = candidate.accept(1).expect("valid");
    let half = snapshot.with_context_scale(0.5);
    assert_eq!(
        half.direction.ladder.thesis_us,
        snapshot.direction.ladder.thesis_us / 2
    );
    assert_eq!(
        half.direction.ladder.risk_us(),
        snapshot.direction.ladder.risk_us()
    );
}
