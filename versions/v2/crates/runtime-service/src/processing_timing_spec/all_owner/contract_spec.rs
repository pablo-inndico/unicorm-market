//! Fresh local accumulators avoid arming the process-global campaign during unit suites.
use super::distribution::{Bound, Distribution};
#[test]
fn dense_and_exact_storage_return_identical_nearest_ranks() {
    let mut exact = Distribution::new(100, 1000);
    let mut dense = Distribution::new(100, 10);
    for n in (0..100).rev() {
        assert!(exact.record(n % 11));
        assert!(dense.record(n % 11));
    }
    assert_eq!(exact.count(), 100);
    let a = exact.finish();
    let b = dense.finish();
    assert_eq!((a.count, a.max, a.ranks), (b.count, b.max, b.ranks));
    assert_eq!(a.tail, 0);
    assert_eq!(b.tail, 0);
}
#[test]
fn dense_tail_is_honest_and_cannot_fabricate_a_passing_rank() {
    let mut d = Distribution::new(100, 10);
    for _ in 0..98 {
        assert!(d.record(3));
    }
    assert!(d.record(100));
    assert!(d.record(200));
    let s = d.finish();
    assert_eq!(s.tail, 2);
    assert_eq!(s.ranks[0], Some(Bound { low: 3, high: 3 }));
    assert_eq!(
        s.ranks[2],
        Some(Bound {
            low: 100,
            high: 200
        })
    );
    assert!(!s.below(50, 50, 50, None));
}
#[test]
fn empty_and_exhausted_storage_never_become_zero_latency_evidence() {
    let mut empty = Distribution::new(0, 100);
    assert!(!empty.record(0));
    let s = empty.finish();
    assert_eq!(s.count, 0);
    assert_eq!(s.ranks, [None; 3]);
    assert!(!s.below(1, 1, 1, None));
    let mut d = Distribution::new(1, 10);
    assert!(d.record(0));
    assert!(!d.record(1));
    let s = d.finish();
    assert_eq!(s.ranks, [Some(Bound { low: 0, high: 0 }); 3]);
    assert!(s.below(1, 1, 1, Some(1)));
    assert!(!d.record(0));
}
