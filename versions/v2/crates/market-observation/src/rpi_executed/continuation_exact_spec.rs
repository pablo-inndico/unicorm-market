use super::*;
use crate::{BoundedReducer, LimitationCode, RpiExecutedTrade, RpiReducerOutcome};
use v2_runtime_core::{SettingsCandidate, SettingsPort};

fn setup() -> (SharedSettingsSnapshot, RpiExecutedReducer) {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.high_rate_queue_capacity = 2;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    let r = RpiExecutedReducer::new(
        settings
            .candidate()
            .operation_profile()
            .policy
            .fast_window_us,
        64,
    )
    .unwrap();
    (settings, r)
}
fn input(n: u64, time: u64, q: f64, nq: Option<f64>) -> RpiExecutedTrade {
    RpiExecutedTrade {
        sequence: n,
        receive_time_us: time,
        total_quantity: q,
        non_rpi_quantity: nq,
    }
}
fn restore(c: &RpiContinuationCursor) -> RpiExecutedReducer {
    let mut builder = RpiRestoreBuilder::new(*c.header(), c.settings(), u64::MAX).unwrap();
    for i in 0..c.header().retained_samples {
        builder.push(c.read(i).unwrap()).unwrap();
    }
    c.validate().unwrap();
    builder.finish().unwrap()
}
fn spectrum(r: &mut RpiExecutedReducer) -> u64 {
    let mut n = 0;
    for exponent in (1_u64..=1985).step_by(64).chain([2046]) {
        n += 1;
        let q = f64::from_bits(exponent << 52);
        assert_eq!(
            r.apply(input(n, n, q, Some(q / 2.0))),
            RpiReducerOutcome::Applied
        );
    }
    n += 1;
    r.apply(input(n, n, f64::from_bits(1), Some(0.0)));
    n
}
#[test]
fn every_captured_word_and_the_next_expiries_survive_actual_restore() {
    let (settings, mut r) = setup();
    let n = spectrum(&mut r);
    let capture = r.begin_continuation(&settings, 100).unwrap();
    assert!(
        capture.header().total_words[..33]
            .iter()
            .all(|word| *word != 0)
    );
    let mut restored = restore(&capture);
    assert_eq!(
        *capture.header(),
        *restored
            .begin_continuation(&settings, 100)
            .unwrap()
            .header()
    );
    let w = r.window_us;
    for next in [
        input(n + 1, w + 1, 0.5, Some(0.25)),
        input(n + 2, w + n, 1.0, Some(0.0)),
    ] {
        assert_eq!(r.apply(next), restored.apply(next));
        assert_eq!(r.snapshot(), restored.snapshot());
        assert_eq!(
            *r.begin_continuation(&settings, u64::MAX).unwrap().header(),
            *restored
                .begin_continuation(&settings, u64::MAX)
                .unwrap()
                .header()
        );
    }
    assert_eq!(r.snapshot().total_quantity, 1.5);
    assert_eq!(r.snapshot().quantity.value, Some(1.25));
}
#[test]
fn each_word_mutation_is_rejected_by_complete_row_content_verification() {
    let (settings, mut r) = setup();
    spectrum(&mut r);
    let capture = r.begin_continuation(&settings, 100).unwrap();
    for kind in 0..2 {
        for word in 0..34 {
            let mut h = *capture.header();
            if kind == 0 {
                h.total_words[word] ^= 1;
            } else {
                h.rpi_words[word] ^= 1;
            }
            let rejected = match RpiRestoreBuilder::new(h, &settings, 100) {
                Err(_) => true,
                Ok(mut builder) => {
                    let rows = (0..h.retained_samples)
                        .try_for_each(|i| builder.push(capture.read(i).unwrap()));
                    rows.is_err() || builder.finish().is_err()
                }
            };
            assert!(rejected, "corrupt aggregate {kind} word {word}");
        }
    }
}
#[test]
fn partial_states_still_verify_rows_and_retained_gaps_survive_maximum_time() {
    let (settings, mut r) = setup();
    r.apply(input(1, 1, 2.0, None));
    let capture = r.begin_continuation(&settings, 100).unwrap();
    let mut h = *capture.header();
    h.total_words[0] ^= 1;
    let mut builder = RpiRestoreBuilder::new(h, &settings, 100).unwrap();
    builder.push(capture.read(0).unwrap()).unwrap();
    assert!(builder.finish().is_err());
    assert_eq!(restore(&capture).snapshot(), r.snapshot());
    r.reset();
    r.apply(input(1, u64::MAX - 1, f64::MAX, Some(f64::MAX / 2.0)));
    r.apply(input(2, u64::MAX, f64::MAX, Some(f64::MAX / 2.0)));
    let capture = r.begin_continuation(&settings, u64::MAX).unwrap();
    assert_eq!(capture.header().arithmetic_gaps, 1);
    let restored = restore(&capture);
    assert_eq!(restored.snapshot(), r.snapshot());
    assert_eq!(restored.snapshot().quantity.value, None);
    assert!(
        restored
            .snapshot()
            .quantity
            .limitations
            .contains(LimitationCode::ArithmeticOverflow)
    );
    let mut bad = *capture.header();
    bad.arithmetic_gaps += 1;
    assert!(RpiRestoreBuilder::new(bad, &settings, u64::MAX).is_err());
}
#[test]
fn numeric_fault_state_is_preserved_without_reconstructing_or_promoting_it() {
    let (settings, mut r) = setup();
    r.apply(input(1, 1, 2.0, Some(1.0)));
    // Simulate an internal inconsistency; the next eviction must fail closed.
    assert!(r.arithmetic.total.checked_remove(1.0));
    r.apply(input(2, r.window_us + 1, 1.0, Some(0.0)));
    let capture = r.begin_continuation(&settings, u64::MAX).unwrap();
    assert!(capture.header().arithmetic_invalid);
    assert_eq!(capture.header().total_quantity, 2.0);
    assert_eq!(r.snapshot().quantity.value, None);
    let mut restored = restore(&capture);
    assert_eq!(
        *restored
            .begin_continuation(&settings, u64::MAX)
            .unwrap()
            .header(),
        *capture.header()
    );
    assert_eq!(restored.snapshot(), r.snapshot());
    restored.reset();
    let empty = restored.begin_continuation(&settings, 1).unwrap();
    assert!(!empty.header().arithmetic_invalid);
    assert_eq!(empty.header().total_words, [0; 34]);
    assert_eq!(empty.header().rpi_words, [0; 34]);
}

#[test]
fn rejected_inputs_cannot_change_hidden_exact_words_or_any_header_field() {
    let (settings, mut r) = setup();
    let n = spectrum(&mut r);
    let before = *r.begin_continuation(&settings, u64::MAX).unwrap().header();
    for invalid in [
        input(n + 1, u64::MAX, f64::NAN, None),
        input(n + 1, u64::MAX, 1.0, Some(2.0)),
        input(n, n + 1, 1.0, Some(0.0)),
        input(n + 1, 1, 1.0, None),
    ] {
        assert!(matches!(
            r.apply(invalid),
            RpiReducerOutcome::RejectedInvalid | RpiReducerOutcome::RejectedOrder
        ));
        assert_eq!(
            *r.begin_continuation(&settings, u64::MAX).unwrap().header(),
            before
        );
    }
}
