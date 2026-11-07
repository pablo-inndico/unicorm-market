use super::*;
use crate::{BoundedReducer, RpiExecutedTrade, RpiReducerOutcome};
use std::sync::Arc;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

fn settings() -> SharedSettingsSnapshot {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.high_rate_queue_capacity = 1;
    SettingsPort::new().apply(c).unwrap()
}
fn reducer(s: &SharedSettingsSnapshot) -> RpiExecutedReducer {
    RpiExecutedReducer::new(s.candidate().operation_profile().policy.fast_window_us, 32).unwrap()
}
fn input(n: u64, time: u64, total: f64, non: Option<f64>) -> RpiExecutedTrade {
    RpiExecutedTrade {
        sequence: n,
        receive_time_us: time,
        total_quantity: total,
        non_rpi_quantity: non,
    }
}
fn restored(c: &RpiContinuationCursor, cut: u64) -> RpiExecutedReducer {
    let mut b = RpiRestoreBuilder::new(*c.header(), c.settings(), cut).unwrap();
    assert!(Arc::ptr_eq(b.settings(), c.settings()));
    for i in 0..c.header().retained_samples {
        b.push(c.read(i).unwrap()).unwrap();
    }
    c.validate().unwrap();
    b.finish().unwrap()
}
fn exact(a: &RpiExecutedReducer, b: &RpiExecutedReducer, s: &SharedSettingsSnapshot, cut: u64) {
    assert_eq!(a.snapshot(), b.snapshot());
    let x = a.begin_continuation(s, cut).unwrap();
    let y = b.begin_continuation(s, cut).unwrap();
    assert_eq!(x.header(), y.header());
    assert_eq!(
        x.header().total_quantity.to_bits(),
        y.header().total_quantity.to_bits()
    );
    assert_eq!(
        x.header().rpi_quantity.to_bits(),
        y.header().rpi_quantity.to_bits()
    );
    for i in 0..x.header().retained_samples {
        let x = x.read(i).unwrap();
        let y = y.read(i).unwrap();
        assert_eq!(x, y);
        assert_eq!(x.total_quantity.to_bits(), y.total_quantity.to_bits());
        assert_eq!(
            x.rpi_quantity.map(f64::to_bits),
            y.rpi_quantity.map(f64::to_bits)
        );
    }
}
#[test]
fn header_is_fixed_copy_state() {
    fn copy<T: Copy>() {}
    copy::<RpiContinuationHeader>();
    assert!(std::mem::size_of::<RpiContinuationHeader>() < 1024);
}

#[test]
fn actual_residue_idle_later_cut_and_next_eviction_restore_without_recomputing_sums() {
    let s = settings();
    let mut r = reducer(&s);
    let w = r.window_us;
    for x in [
        input(1, 1, 1e16, Some(5e15)),
        input(2, 2, 1.0, Some(0.5)),
        input(3, 3, 1.0, Some(0.5)),
        input(4, w + 1, 0.0, Some(0.0)),
    ] {
        assert_eq!(r.apply(x), RpiReducerOutcome::Applied);
    }
    assert_eq!(r.snapshot().total_quantity.to_bits(), 2.0f64.to_bits());
    let cut = w * 10;
    let c = r.begin_continuation(&s, cut).unwrap();
    assert_eq!(
        c.header().retained_samples,
        3,
        "cut is not a new expiry time"
    );
    assert!(Arc::ptr_eq(c.settings(), &s));
    let mut b = restored(&c, cut);
    exact(&r, &b, &s, cut);
    let next = input(5, w + 2, -0.0, Some(0.0));
    assert_eq!(r.apply(next), b.apply(next));
    exact(&r, &b, &s, cut);
}

#[test]
fn actual_all_kinds_deadlines_capacity_loss_rejection_clone_and_reset_match() {
    let s = settings();
    let mut r = reducer(&s);
    let w = r.window_us;
    for n in 1..=34 {
        r.apply(input(n, n, 2.0, if n % 3 == 0 { None } else { Some(1.0) }));
    }
    let c = r.begin_continuation(&s, w).unwrap();
    let mut b = restored(&c, w);
    exact(&r, &b, &s, w);
    for x in [
        input(34, w, 2.0, None),
        input(35, 33, 2.0, None),
        input(35, 34, f64::NAN, None),
        input(35, 34, -0.0, Some(0.0)),
        input(36, w + 34, f64::MAX, Some(f64::MAX / 2.0)),
        input(37, w + 35, f64::MAX, Some(f64::MAX / 2.0)),
        input(38, 2 * w + 35, 0.0, Some(0.0)),
    ] {
        assert_eq!(r.apply(x), b.apply(x));
        exact(&r, &b, &s, 4 * w);
        let current = r.begin_continuation(&s, 4 * w).unwrap();
        exact(&r, &restored(&current, 4 * w), &s, 4 * w);
    }
    let mut cloned = r.clone();
    cloned.reset();
    assert_eq!(c.validate(), Ok(()));
    cloned.apply(input(1, 1, 2.0, None));
    exact(&r, &b, &s, 4 * w);
    r.reset();
    assert_eq!(c.validate(), Err(RpiContinuationError::Reset));
    exact(
        &r,
        &restored(&r.begin_continuation(&s, w).unwrap(), w),
        &s,
        w,
    );
}

#[test]
fn matching_settings_preserves_the_correct_fraction_after_large_expiry() {
    let s = settings();
    let mut r = reducer(&s);
    let w = r.window_us;
    for x in [
        input(1, 1, 1e16, Some(1e16)),
        input(2, 2, 1.0, Some(0.0)),
        input(3, w + 1, 0.5, Some(0.5)),
    ] {
        r.apply(x);
    }
    let before = r.snapshot();
    assert_eq!(before.total_quantity, 1.5);
    assert_eq!(before.share.value, Some(2.0 / 3.0));
    let cursor = r.begin_continuation(&s, w * 2).unwrap();
    exact(&r, &restored(&cursor, w * 2), &s, w * 2);
    assert_eq!(r.snapshot(), before);
}

#[test]
fn invalid_or_excess_restore_rows_are_sticky_terminal_and_never_expose_partial_state() {
    let s = settings();
    let mut r = reducer(&s);
    r.apply(input(1, 1, 1.0, Some(0.5)));
    let c = r.begin_continuation(&s, 100).unwrap();
    let row = c.read(0).unwrap();
    for bad in [
        RpiContinuationRow {
            receive_time_us: 0,
            ..row
        },
        RpiContinuationRow {
            total_quantity: f64::NAN,
            ..row
        },
        RpiContinuationRow {
            rpi_quantity: Some(2.0),
            ..row
        },
        RpiContinuationRow {
            missing_provider_quantity: true,
            ..row
        },
    ] {
        let mut b = RpiRestoreBuilder::new(*c.header(), &s, 100).unwrap();
        assert!(b.push(bad).is_err());
        assert!(b.push(row).is_err());
        assert!(b.finish().is_err());
    }
    let mut b = RpiRestoreBuilder::new(*c.header(), &s, 100).unwrap();
    b.push(row).unwrap();
    assert!(b.push(row).is_err());
    assert!(b.finish().is_err());
    assert!(RpiRestoreBuilder::new(*c.header(), &s, 0).is_err());
    type Mutate = fn(&mut RpiContinuationHeader);
    for f in [
        |h: &mut RpiContinuationHeader| h.schema_version += 1,
        |h| h.settings_fingerprint ^= 1,
        |h| h.window_us += 1,
        |h| h.capacity = 262_145,
        |h| h.total_quantity = f64::INFINITY,
        |h| h.covered_non_rpi = usize::MAX,
        |h| h.last_sequence = None,
        |h| h.retained_samples = 0,
    ] as [Mutate; 8]
    {
        let mut h = *c.header();
        f(&mut h);
        assert!(RpiRestoreBuilder::new(h, &s, 100).is_err());
    }
    let mut h = *c.header();
    h.covered_non_rpi = 0;
    assert!(RpiRestoreBuilder::new(h, &s, 100).is_err());
    exact(&r, &restored(&c, 100), &s, 100);
}

#[test]
fn expiry_retains_the_positive_denominator_and_restores_its_exact_fraction() {
    let s = settings();
    let mut r = reducer(&s);
    let w = r.window_us;
    for x in [
        input(1, 1, 1e16, Some(1e16)),
        input(2, 2, 1.0, Some(0.0)),
        input(3, w + 1, 0.0, Some(0.0)),
    ] {
        r.apply(x);
    }
    assert_eq!(r.snapshot().total_quantity, 1.0);
    assert_eq!(r.snapshot().quantity.value, Some(1.0));
    assert_eq!(r.snapshot().share.value, Some(1.0));
    let c = r.begin_continuation(&s, 2 * w).unwrap();
    exact(&r, &restored(&c, 2 * w), &s, 2 * w);
}

#[test]
fn retained_overflow_placeholder_requires_its_original_overflow_deadline() {
    let s = settings();
    let mut r = reducer(&s);
    r.apply(input(1, 1, f64::MAX, Some(f64::MAX / 2.0)));
    r.apply(input(2, 2, f64::MAX, Some(f64::MAX / 2.0)));
    let c = r.begin_continuation(&s, 100).unwrap();
    exact(&r, &restored(&c, 100), &s, 100);
    for deadline in [0, c.header().overflow_until_us - 1] {
        let mut h = *c.header();
        h.overflow_until_us = deadline;
        let mut b = RpiRestoreBuilder::new(h, &s, 100).unwrap();
        let result = (0..h.retained_samples).try_for_each(|i| b.push(c.read(i).unwrap()));
        assert!(
            result.is_err(),
            "overflow placeholder accepted without its stored failure deadline"
        );
        assert!(b.finish().is_err());
    }
}

#[test]
fn saturated_overflow_deadline_preserves_the_retained_gap_after_restore() {
    let s = settings();
    let mut r = reducer(&s);
    r.apply(input(1, u64::MAX - 1, f64::MAX, Some(f64::MAX / 2.0)));
    assert_eq!(
        r.apply(input(2, u64::MAX, f64::MAX, Some(f64::MAX / 2.0))),
        RpiReducerOutcome::AppliedOverflow
    );
    let c = r.begin_continuation(&s, u64::MAX).unwrap();
    assert_eq!(c.header().overflow_until_us, u64::MAX);
    let mut b = restored(&c, u64::MAX);
    exact(&r, &b, &s, u64::MAX);
    let next = input(3, u64::MAX, 0.0, Some(0.0));
    assert_eq!(r.apply(next), b.apply(next));
    exact(&r, &b, &s, u64::MAX);
}

#[test]
fn unsupported_export_profile_does_not_shrink_or_stop_the_live_owner() {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.high_rate_queue_capacity = 8193;
    let s = SettingsPort::new().apply(candidate).unwrap();
    let mut r = RpiExecutedReducer::new(
        s.candidate().operation_profile().policy.fast_window_us,
        8193 * 32,
    )
    .unwrap();
    assert_eq!(r.apply(input(1, 1, 1.0, None)), RpiReducerOutcome::Applied);
    let before = r.snapshot();
    assert!(matches!(
        r.begin_continuation(&s, 100),
        Err(RpiContinuationError::Unsupported)
    ));
    assert_eq!(r.snapshot(), before);
    assert_eq!(r.capacity(), 8193 * 32);
    assert_eq!(r.apply(input(2, 2, 1.0, None)), RpiReducerOutcome::Applied);
    let mut h = reducer(&settings())
        .begin_continuation(&settings(), 100)
        .unwrap()
        .header()
        .to_owned();
    h.capacity = usize::MAX;
    assert!(matches!(
        RpiRestoreBuilder::new(h, &s, 100),
        Err(RpiContinuationError::Unsupported)
    ));
}
