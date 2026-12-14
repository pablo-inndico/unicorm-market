use super::*;
use std::cell::Cell;

#[test]
fn idle_and_nested_writer_reads_run_once_without_waiting() {
    let fence = CurrencyFence::default();
    let calls = Cell::new(0);
    let read = || {
        calls.set(calls.get() + 1);
        17
    };
    assert_eq!(fence.read_with(read), (true, 17));
    let first = fence.begin();
    let second = fence.begin();
    assert_eq!(fence.read_with(read), (false, 17));
    drop(first);
    assert_eq!(fence.read_with(read), (false, 17));
    drop(second);
    assert_eq!(fence.read_with(read), (true, 17));
    assert_eq!(calls.get(), 4);
    assert_eq!(fence.revision.load(Ordering::SeqCst), 2);
}

#[test]
fn completed_or_remaining_writer_during_callback_invalidates_that_pass() {
    let fence = CurrencyFence::default();
    let (coherent, value) = fence.read_with(|| {
        drop(fence.begin());
        23
    });
    assert!(!coherent);
    assert_eq!(value, 23);
    let (coherent, writer) = fence.read_with(|| fence.begin());
    assert!(!coherent);
    drop(writer);
    assert_eq!(fence.read_with(|| 31), (true, 31));
}

#[test]
fn writer_unwind_releases_registration_and_publishes_revision() {
    let fence = CurrencyFence::default();
    let result = std::panic::catch_unwind(|| {
        let _writer = fence.begin();
        assert!(!fence.read_with(|| ()).0);
        panic!("intentional writer unwind");
    });
    assert!(result.is_err());
    assert_eq!(fence.active.load(Ordering::SeqCst), 0);
    assert_eq!(fence.revision.load(Ordering::SeqCst), 1);
    assert!(fence.read_with(|| ()).0);
}

#[test]
fn writer_count_exhaustion_never_wraps_or_decrements_an_unregistered_writer() {
    let fence = CurrencyFence::default();
    fence.active.store(usize::MAX, Ordering::SeqCst);
    drop(fence.begin());
    assert_eq!(fence.active.load(Ordering::SeqCst), usize::MAX);
    assert!(fence.exhausted.load(Ordering::SeqCst));
    assert_eq!(fence.read_with(|| 37), (false, 37));
}

#[test]
fn revision_exhaustion_remains_sticky_even_if_a_numeric_word_is_reset() {
    let fence = CurrencyFence::default();
    fence.revision.store(u64::MAX, Ordering::SeqCst);
    drop(fence.begin());
    assert_eq!(fence.revision.load(Ordering::SeqCst), u64::MAX);
    assert_eq!(fence.active.load(Ordering::SeqCst), 0);
    assert!(!fence.read_with(|| ()).0);
    // Test-only corruption cannot undo the separate fail-closed state.
    fence.revision.store(0, Ordering::SeqCst);
    assert_eq!(fence.read_with(|| 41), (false, 41));
}

#[test]
fn separate_fences_preserve_other_roles_during_overlap() {
    let first = CurrencyFence::default();
    let second = CurrencyFence::default();
    let first_writer = first.begin();
    assert!(!first.read_with(|| ()).0);
    assert_eq!(second.read_with(|| 43), (true, 43));
    let (coherent, value) = second.read_with(|| {
        drop(first.begin());
        47
    });
    assert!(coherent);
    assert_eq!(value, 47);
    drop(first_writer);
    assert!(first.read_with(|| ()).0);
}
