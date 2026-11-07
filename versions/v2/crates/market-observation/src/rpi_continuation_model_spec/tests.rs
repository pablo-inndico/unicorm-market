use super::{ring::Ring, *};

fn capture(ring: &Ring) -> Cursor {
    ring.snapshot(42, [77; 8], Duration::from_secs(5)).unwrap()
}

#[test]
fn differential_ring_preserves_words_and_eviction_across_non_page_aligned_capacities() {
    use std::collections::VecDeque;
    for capacity in [1, 2, 3, 127, 128, 129, 255, 257] {
        let mut ring = Ring::new(capacity, 1);
        let mut expected = VecDeque::new();
        for step in 1_u64..=2_000 {
            if step % 41 == 0 {
                ring.reset();
                expected.clear();
            }
            if step % 7 == 0 {
                assert_eq!(ring.pop_front(), expected.pop_front());
            }
            let words = [step, step ^ 0x55aa, (-0.0_f64).to_bits(), step % 3];
            let evicted = if expected.len() == capacity {
                expected.pop_front()
            } else {
                None
            };
            expected.push_back(words);
            assert_eq!(ring.push(words), evicted);
            let frozen = capture(&ring);
            assert_eq!(frozen.fence, 42);
            assert_eq!(frozen.scalar_bits, [77; 8]);
            assert_eq!(frozen.len, expected.len());
            for (offset, value) in expected.iter().enumerate() {
                assert_eq!(frozen.read(offset), Ok(*value));
            }
        }
    }
}

#[test]
fn cursor_never_moves_its_fenced_range_after_overwrite_or_reset() {
    let mut ring = Ring::new(3, 1);
    for ordinal in 1..=3 {
        ring.push([ordinal; 4]);
    }
    let a = capture(&ring);
    ring.push([4; 4]);
    assert_eq!(a.read(0), Err(ReadError::Overwritten));
    assert_eq!(
        a.read(1),
        Ok([2; 4]),
        "unchanged original slots retain their expected tag"
    );
    let b = capture(&ring);
    ring.reset();
    ring.push([5; 4]);
    assert_eq!(b.read(0), Err(ReadError::Reset));
    assert_eq!(capture(&ring).read(0), Ok([5; 4]));
}

#[test]
fn actual_boxes_are_freed_while_the_old_weak_directory_and_one_page_reader_survive() {
    let mut ring = Ring::new(PAGE_SLOTS * 3, 1);
    for ordinal in 1..=(PAGE_SLOTS * 3) as u64 {
        ring.push([ordinal; 4]);
    }
    let cursor = capture(&ring);
    let released = ring.released_bytes.clone();
    let held_page = cursor.directory.pages[1].upgrade().unwrap();
    drop(ring);
    let page_bytes = std::mem::size_of::<[Slot; PAGE_SLOTS]>();
    assert_eq!(released.load(Ordering::SeqCst), page_bytes * 2);
    assert_eq!(cursor.read(0), Err(ReadError::OwnerGone));
    assert!(cursor.directory.pages[0].upgrade().is_none());
    drop(held_page);
    assert_eq!(released.load(Ordering::SeqCst), page_bytes * 3);
    assert_eq!(
        cursor.directory.pages.len(),
        3,
        "weak directory remains alive after every slot Box is gone"
    );
}

#[test]
fn all_seqcst_interleavings_require_both_expected_tags_not_merely_equal_tags() {
    #[derive(Clone, Copy)]
    struct State {
        tag: u64,
        words: Words,
        observed: Words,
        first: u64,
        last: u64,
    }
    fn visit(writer: usize, reader: usize, expected: u64, state: State, cases: &mut usize) {
        if writer == 6 && reader == 6 {
            *cases += 1;
            if state.first == expected && state.last == expected {
                let correct = if expected == 3 {
                    [11, 22, 33, 44]
                } else {
                    [55, 66, 77, 88]
                };
                assert_eq!(
                    state.observed, correct,
                    "accepted mixed-version payload in the SeqCst total-order model"
                );
            }
            return;
        }
        if writer < 6 {
            let mut next = state;
            match writer {
                0 => next.tag = 4,
                5 => next.tag = 5,
                word => next.words[word - 1] = [55, 66, 77, 88][word - 1],
            }
            visit(writer + 1, reader, expected, next, cases);
        }
        if reader < 6 {
            let mut next = state;
            match reader {
                0 => next.first = state.tag,
                5 => next.last = state.tag,
                word => next.observed[word - 1] = state.words[word - 1],
            }
            visit(writer, reader + 1, expected, next, cases);
        }
    }
    for expected in [3, 5] {
        let mut cases = 0;
        visit(
            0,
            0,
            expected,
            State {
                tag: 3,
                words: [11, 22, 33, 44],
                observed: [0; 4],
                first: 0,
                last: 0,
            },
            &mut cases,
        );
        assert_eq!(cases, 924);
    }
    let slot = Slot::new();
    slot.write(2, [55, 66, 77, 88]);
    assert!(
        slot.read(1).is_none(),
        "equal tag5 reads cannot satisfy expected tag3"
    );
}

#[test]
fn cancellation_deadline_and_exhaustion_do_not_require_another_market_input() {
    let mut ring = Ring::new(3, 1);
    ring.push([1; 4]);
    let cancelled = capture(&ring);
    cancelled.cancel();
    assert_eq!(cancelled.read(0), Err(ReadError::Cancelled));
    let expired = ring.snapshot(1, [0; 8], Duration::ZERO).unwrap();
    assert_eq!(expired.read(0), Err(ReadError::Expired));
    let old = capture(&ring);
    ring.next_ordinal = MAX_ORDINAL + 1;
    ring.push([2; 4]);
    assert_eq!(old.read(0), Err(ReadError::Exhausted));
    assert!(matches!(
        ring.snapshot(1, [0; 8], Duration::from_secs(1)),
        Err(ReadError::Exhausted)
    ));
    ring.push([3; 4]);
    ring.push([4; 4]);
    assert_eq!(ring.pop_front(), Some([2; 4]));
    ring.reset();
    ring.push([5; 4]);
    assert_eq!(
        ring.pop_front(),
        Some([5; 4]),
        "live writer cannot stop at export-tag exhaustion"
    );
}

#[test]
fn reset_epoch_exhaustion_and_deep_clone_never_reuse_an_export_capability() {
    let mut ring = Ring::new(3, 1);
    for ordinal in 1..=3 {
        ring.push([ordinal; 4]);
    }
    let original = capture(&ring);
    let mut independent = ring.deep_clone(2);
    independent.push([4; 4]);
    assert_eq!(original.read(0), Ok([1; 4]));
    assert_eq!(capture(&independent).read(0), Ok([2; 4]));
    ring.directory
        .control
        .reset
        .store(u64::MAX, Ordering::SeqCst);
    ring.reset();
    ring.push([9; 4]);
    assert_eq!(original.read(0), Err(ReadError::Exhausted));
    assert_eq!(ring.pop_front(), Some([9; 4]));
}
