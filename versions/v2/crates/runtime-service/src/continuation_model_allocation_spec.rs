//! TEST ONLY: reuse the existing allocator; no new allocator or unsafe code.
use std::{
    sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering},
    time::{Duration, Instant},
};

#[path = "../../market-observation/src/rpi_continuation_model_spec.rs"]
mod model;

struct Entry {
    state: AtomicU8,
    address: AtomicUsize,
    bytes: AtomicUsize,
}
impl Entry {
    const fn new() -> Self {
        Self {
            state: AtomicU8::new(0),
            address: AtomicUsize::new(0),
            bytes: AtomicUsize::new(0),
        }
    }
}

pub(super) struct Tracker<const N: usize> {
    epoch: AtomicU64,
    in_flight: AtomicUsize,
    valid: AtomicBool,
    entries: [Entry; N],
    live: AtomicUsize,
    peak: AtomicUsize,
    baseline_frees: AtomicUsize,
    allocation_calls: AtomicUsize,
}

pub(super) static OWNED: Tracker<8192> = Tracker::new();

#[derive(Debug)]
struct Sample {
    peak: usize,
    post_teardown: usize,
    baseline_frees: usize,
    allocation_calls: usize,
    valid: bool,
}
struct Guard<'a, const N: usize> {
    tracker: &'a Tracker<N>,
    epoch: u64,
    stopped: bool,
}

impl<const N: usize> Tracker<N> {
    const fn new() -> Self {
        assert!(N > 0);
        Self {
            epoch: AtomicU64::new(0),
            in_flight: AtomicUsize::new(0),
            valid: AtomicBool::new(true),
            entries: [const { Entry::new() }; N],
            live: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
            baseline_frees: AtomicUsize::new(0),
            allocation_calls: AtomicUsize::new(0),
        }
    }

    fn active(&self, operation: impl FnOnce()) {
        let epoch = self.epoch.load(Ordering::SeqCst);
        if epoch & 1 == 0 {
            return;
        }
        if self.checked_change(&self.in_flight, 1, true).is_none() {
            return;
        }
        // A callback delayed across stop/reset cannot mutate a later epoch.
        if self.epoch.load(Ordering::SeqCst) == epoch && self.valid.load(Ordering::SeqCst) {
            operation();
        }
        self.checked_change(&self.in_flight, 1, false);
    }

    fn checked_change(&self, counter: &AtomicUsize, amount: usize, add: bool) -> Option<usize> {
        match counter.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |value| {
            if add {
                value.checked_add(amount)
            } else {
                value.checked_sub(amount)
            }
        }) {
            Ok(previous) => Some(if add {
                previous + amount
            } else {
                previous - amount
            }),
            Err(_) => {
                self.valid.store(false, Ordering::SeqCst);
                None
            }
        }
    }

    pub(super) fn on_alloc(&self, address: usize, bytes: usize) {
        self.active(|| {
            let start = (address >> 3).wrapping_mul(0x9e37_79b9) % N;
            for offset in 0..N {
                let entry = &self.entries[(start + offset) % N];
                let state = entry.state.load(Ordering::SeqCst);
                if (state == 0 || state == 3)
                    && entry
                        .state
                        .compare_exchange(state, 1, Ordering::SeqCst, Ordering::SeqCst)
                        .is_ok()
                {
                    entry.address.store(address, Ordering::SeqCst);
                    entry.bytes.store(bytes, Ordering::SeqCst);
                    if let Some(live) = self.checked_change(&self.live, bytes, true) {
                        self.peak.fetch_max(live, Ordering::SeqCst);
                    }
                    self.checked_change(&self.allocation_calls, 1, true);
                    entry.state.store(2, Ordering::SeqCst);
                    return;
                }
            }
            self.valid.store(false, Ordering::SeqCst); // fixed registry exhausted
        });
    }

    pub(super) fn on_free(&self, address: usize) {
        self.active(|| {
            let start = (address >> 3).wrapping_mul(0x9e37_79b9) % N;
            for offset in 0..N {
                let entry = &self.entries[(start + offset) % N];
                let state = entry.state.load(Ordering::SeqCst);
                if state == 0 {
                    break;
                }
                if state == 2 && entry.address.load(Ordering::SeqCst) == address {
                    let bytes = entry.bytes.load(Ordering::SeqCst);
                    entry.state.store(3, Ordering::SeqCst);
                    self.checked_change(&self.live, bytes, false);
                    return;
                }
            }
            // Pre-measurement frees do not subtract owned bytes or hide peak.
            self.checked_change(&self.baseline_frees, 1, true);
        });
    }

    pub(super) fn on_realloc(&self) {
        // Called BEFORE System.realloc, regardless of ownership or success.
        // No realloc-address/ABA approximation may become passing evidence.
        self.active(|| {
            self.valid.store(false, Ordering::SeqCst);
        });
    }

    fn begin(&self) -> Guard<'_, N> {
        assert_eq!(
            self.epoch.load(Ordering::SeqCst) & 1,
            0,
            "nested allocation measurement"
        );
        assert_eq!(
            self.in_flight.load(Ordering::SeqCst),
            0,
            "previous callbacks remain active"
        );
        for entry in &self.entries {
            entry.state.store(0, Ordering::SeqCst);
        }
        self.live.store(0, Ordering::SeqCst);
        self.peak.store(0, Ordering::SeqCst);
        self.baseline_frees.store(0, Ordering::SeqCst);
        self.allocation_calls.store(0, Ordering::SeqCst);
        self.valid.store(true, Ordering::SeqCst);
        let epoch = self
            .epoch
            .load(Ordering::SeqCst)
            .checked_add(1)
            .filter(|epoch| *epoch < u64::MAX)
            .expect("measurement epoch exhausted");
        self.epoch.store(epoch, Ordering::SeqCst);
        Guard {
            tracker: self,
            epoch,
            stopped: false,
        }
    }

    fn measure(&self, operation: impl FnOnce()) -> Sample {
        let guard = self.begin();
        operation();
        guard.finish()
    }
}

impl<const N: usize> Guard<'_, N> {
    fn stop(&mut self) {
        if self.stopped {
            return;
        }
        self.tracker.epoch.store(self.epoch + 1, Ordering::SeqCst);
        let deadline = Instant::now() + Duration::from_secs(1);
        while self.tracker.in_flight.load(Ordering::SeqCst) != 0 {
            if Instant::now() >= deadline {
                self.tracker.valid.store(false, Ordering::SeqCst);
                break;
            }
            std::thread::yield_now();
        }
        self.stopped = true;
    }

    fn finish(mut self) -> Sample {
        self.stop();
        Sample {
            peak: self.tracker.peak.load(Ordering::SeqCst),
            post_teardown: self.tracker.live.load(Ordering::SeqCst),
            baseline_frees: self.tracker.baseline_frees.load(Ordering::SeqCst),
            allocation_calls: self.tracker.allocation_calls.load(Ordering::SeqCst),
            valid: self.tracker.valid.load(Ordering::SeqCst),
        }
    }
}

fn certified_backing_bytes(sample: &Sample, expected_bytes: usize) -> Option<usize> {
    (sample.valid
        && sample.allocation_calls == 1
        && sample.baseline_frees == 0
        && sample.post_teardown == 0
        && sample.peak == expected_bytes)
        .then_some(expected_bytes)
}
impl<const N: usize> Drop for Guard<'_, N> {
    fn drop(&mut self) {
        self.stop();
    }
}

#[test]
fn owned_tracker_cannot_hide_new_allocations_behind_baseline_frees_or_realloc() {
    let tracker = Tracker::<8>::new();
    let measured = tracker.measure(|| {
        tracker.on_free(999); // unknown pre-baseline allocation
        tracker.on_alloc(8, 100);
        tracker.on_alloc(16, 200);
        tracker.on_free(8);
        tracker.on_alloc(8, 50); // address reuse after explicit destruction
        tracker.on_free(8);
        tracker.on_free(16);
    });
    assert!(measured.valid);
    assert_eq!(measured.peak, 300);
    assert_eq!(measured.post_teardown, 0);
    assert_eq!(measured.baseline_frees, 1);
    let invalid = tracker.measure(|| tracker.on_realloc());
    assert!(!invalid.valid);
    let full = Tracker::<1>::new();
    assert!(
        !full
            .measure(|| {
                full.on_alloc(8, 100);
                full.on_alloc(16, 200);
            })
            .valid
    );
}

#[test]
fn owned_tracker_restores_instrumentation_after_unwind() {
    let tracker = Tracker::<8>::new();
    let interrupted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        tracker.measure(|| {
            tracker.on_alloc(8, 100);
            panic!("controlled observer-scope unwind");
        });
    }));
    assert!(interrupted.is_err());
    assert_eq!(tracker.epoch.load(Ordering::SeqCst) & 1, 0);
    assert!(tracker.measure(|| {}).valid);
}

#[test]
fn owned_tracker_rejects_arithmetic_wrap_instead_of_panicking_or_undercounting() {
    let tracker = Tracker::<8>::new();
    let overflow = tracker.measure(|| {
        tracker.on_alloc(8, usize::MAX);
        tracker.on_alloc(16, 1);
    });
    assert!(!overflow.valid);
    let underflow = tracker.measure(|| {
        tracker.on_alloc(8, 100);
        tracker.live.store(99, Ordering::SeqCst); // synthetic corrupted accounting
        tracker.on_free(8);
    });
    assert!(!underflow.valid);
    for counter in [&tracker.baseline_frees, &tracker.allocation_calls] {
        let overflow = tracker.measure(|| {
            counter.store(usize::MAX, Ordering::SeqCst);
            if std::ptr::eq(counter, &tracker.baseline_frees) {
                tracker.on_free(999);
            } else {
                tracker.on_alloc(8, 1);
            }
        });
        assert!(!overflow.valid);
    }
}

#[test]
fn frozen_backing_credit_rejects_extra_allocations_even_after_full_teardown() {
    let tracker = Tracker::<8>::new();
    let clean = tracker.measure(|| {
        tracker.on_alloc(8, 100);
        tracker.on_free(8);
    });
    assert_eq!(certified_backing_bytes(&clean, 100), Some(100));
    let contaminated = tracker.measure(|| {
        tracker.on_alloc(8, 100);
        tracker.on_free(8);
        tracker.on_alloc(16, 80);
        tracker.on_free(16);
    });
    assert_eq!(contaminated.peak, 100);
    assert_eq!(contaminated.post_teardown, 0);
    assert_eq!(certified_backing_bytes(&contaminated, 100), None);
}

#[test]
#[ignore = "isolated release-only Rust-global-allocator-observed MODEL bytes, not production/RSS proof"]
fn maximum_continuation_model_allocations_preserve_the_export_budget() {
    // Historical VecDeque baseline only, no longer current production layout.
    #[repr(C)]
    struct FrozenLegacyContribution {
        _receive_time_us: u64,
        _total_quantity: f64,
        _rpi_quantity: Option<f64>,
        _missing_provider_quantity: bool,
    }
    assert_eq!(std::mem::size_of::<FrozenLegacyContribution>(), 40);
    let capacity = 262_144;
    let original = OWNED.measure(|| {
        let legacy = std::hint::black_box(
            std::collections::VecDeque::<FrozenLegacyContribution>::with_capacity(capacity),
        );
        std::hint::black_box(&legacy);
        drop(legacy);
    });
    // Frozen characterized 40-byte legacy backing. Fail rather than
    // silently crediting a different layout or any unrelated allocation.
    let backing_bytes = certified_backing_bytes(&original, capacity * 40)
        .expect("historical model reference must contain exactly its one frozen allocation");
    for (rate, replacement, bound) in [(20, false, 256 * 1024), (40, true, 512 * 1024)] {
        let measured = OWNED.measure(|| model::run_profile_for_allocator_test(rate, replacement));
        assert!(
            measured.valid,
            "realloc, registry overflow or unquiescent measurement invalidates ALL memory evidence"
        );
        let extra = measured
            .peak
            .checked_sub(backing_bytes)
            .expect("model peak below existing backing is not comparable evidence");
        println!(
            "CONTINUATION_MODEL_ALLOCATOR=required_appends_per_s={};replacement={replacement};frozen_legacy_backing_requested_bytes={};model_peak_owned_requested_bytes={};extra_peak_requested_bytes={extra};post_teardown_owned_bytes={};unknown_baseline_frees={};excluded_static_tracker_bytes={};stacks_rss_unobserved_allocations_included=false;production_exporter=false;current_production_backing_credit=false",
            rate * 1000,
            backing_bytes,
            measured.peak,
            measured.post_teardown,
            measured.baseline_frees,
            std::mem::size_of_val(&OWNED)
        );
        assert!(
            extra <= bound,
            "measured model export bytes {extra} exceed approved {bound} budget"
        );
    }
}
