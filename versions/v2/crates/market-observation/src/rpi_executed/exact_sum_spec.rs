use super::*;

#[test]
fn fixed_storage_and_canonical_zero() {
    let mut sum = ExactQuantity::default();
    assert_eq!(std::mem::size_of_val(&sum), 272);
    assert_eq!(sum.rounded().unwrap().to_bits(), 0);
    for zero in [0.0, -0.0] {
        assert!(sum.checked_add(zero));
        assert!(sum.checked_remove(zero));
        assert_eq!(sum.words, [0; 34]);
        assert_eq!(sum.rounded().unwrap().to_bits(), 0);
    }
}

#[test]
fn every_exponent_and_mantissa_boundary_round_trips() {
    for exponent in 0_u64..2047 {
        for mantissa in [0, 1, (1_u64 << 51), (1_u64 << 52) - 1] {
            let bits = exponent << 52 | mantissa;
            let value = f64::from_bits(bits);
            let mut sum = ExactQuantity::default();
            assert!(sum.checked_add(value), "add {bits:016x}");
            assert_eq!(sum.rounded().map(f64::to_bits), Some(bits));
            assert!(sum.checked_remove(value));
            assert_eq!(sum.words, [0; 34]);
        }
    }
}

#[test]
fn invalid_inputs_leave_every_word_unchanged() {
    let mut words = [0; 34];
    words[0] = 7;
    let mut sum = ExactQuantity { words };
    for value in [
        -1.0,
        -f64::MIN_POSITIVE,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        assert!(!sum.checked_add(value));
        assert_eq!(sum.words, words);
        assert!(!sum.checked_remove(value));
        assert_eq!(sum.words, words);
    }
}

#[test]
fn borrow_and_word_overflow_are_transactional() {
    let mut empty = ExactQuantity::default();
    assert!(!empty.checked_remove(f64::from_bits(1)));
    assert_eq!(empty.words, [0; 34]);
    let mut full = ExactQuantity {
        words: [u64::MAX; 34],
    };
    assert!(!full.checked_add(f64::from_bits(1)));
    assert_eq!(full.words, [u64::MAX; 34]);
    assert_eq!(full.rounded(), None);
}

#[test]
fn raw_subnormal_and_normal_boundaries_round_correctly() {
    for bits in [1_u64, (1_u64 << 52) - 1, 1_u64 << 52, (1_u64 << 53) - 1] {
        let mut words = [0; 34];
        words[0] = bits;
        assert_eq!(
            ExactQuantity { words }.rounded().map(f64::to_bits),
            Some(bits)
        );
    }
}

#[test]
fn independent_fraction_vectors_cover_rounding_carry_borrow_and_cancellation() {
    let mut sum = ExactQuantity::default();
    let mut operations = 0;
    for line in include_str!("../../../../fixtures/rpi-exact-sum-vectors.txt").lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        match fields.first().copied() {
            Some("#") | None => continue,
            Some("R") => {
                sum = ExactQuantity::default();
                continue;
            }
            _ => {}
        }
        let value = f64::from_bits(u64::from_str_radix(fields[1], 16).unwrap());
        assert!(
            match fields[0] {
                "+" => sum.checked_add(value),
                "-" => sum.checked_remove(value),
                _ => panic!("unknown independent oracle operation"),
            },
            "{line}"
        );
        let expected =
            (fields[2] != "overflow").then(|| u64::from_str_radix(fields[2], 16).unwrap());
        assert_eq!(sum.rounded().map(f64::to_bits), expected, "{line}");
        operations += 1;
    }
    assert!(
        operations > 1000,
        "independent oracle fixture was truncated"
    );
}

#[test]
fn repeated_full_scale_cancellation_leaves_the_smallest_live_quantity() {
    let tiny = f64::from_bits(1);
    let mut sum = ExactQuantity::default();
    for _ in 0..10_000 {
        assert!(sum.checked_add(f64::MAX));
        assert!(sum.checked_add(tiny));
        assert!(sum.checked_remove(f64::MAX));
        assert_eq!(sum.rounded().map(f64::to_bits), Some(1));
        assert!(sum.checked_remove(tiny));
        assert_eq!(sum.words, [0; 34]);
    }
}
