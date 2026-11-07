use super::*;
#[test]
fn actual_backing_layout_keeps_the_five_word_slot() {
    assert_eq!(std::mem::size_of::<Slot>(), 40);
}

#[test]
fn actual_ring_matches_vec_deque_across_kinds_wrap_pop_reset_and_clone() {
    use std::collections::VecDeque;
    for capacity in [1, 2, 3, 127, 128, 129, 255, 257] {
        let mut ring = ContributionRing::new(capacity);
        let mut expected = VecDeque::new();
        for n in 1..=1000 {
            if n % 41 == 0 {
                ring.clear();
                expected.clear();
            }
            if n % 7 == 0 {
                assert_eq!(
                    ring.pop_front().map(Contribution::words),
                    expected.pop_front()
                );
            }
            let value = Contribution {
                receive_time_us: n,
                total_quantity: if n % 3 == 2 { 0.0 } else { -0.0 },
                rpi_quantity: (n % 3 == 0).then_some(-0.0),
                missing_provider_quantity: n % 3 == 1,
            };
            if expected.len() == capacity {
                expected.pop_front();
                ring.pop_front();
            }
            expected.push_back(value.words());
            ring.push_back(value);
            assert_eq!(ring.len(), expected.len());
            assert_eq!(
                ring.front().map(Contribution::words),
                expected.front().copied()
            );
            let cursor = ring
                .capture(Instant::now() + std::time::Duration::from_secs(2))
                .unwrap();
            for (i, words) in expected.iter().enumerate() {
                assert_eq!(cursor.read(i), Ok(*words));
            }
            if n % 99 == 0 {
                let mut cloned = ring.clone();
                assert!(!Arc::ptr_eq(&ring.directory, &cloned.directory));
                cloned.clear();
                cloned.push_back(value);
                for (i, words) in expected.iter().enumerate() {
                    assert_eq!(cursor.read(i), Ok(*words));
                }
            }
        }
    }
}
