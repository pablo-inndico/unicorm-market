//! Caller-visible requested heap only, not allocator internals, stacks or RSS.
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
#[derive(Default)]
pub struct Counts {
    live: AtomicUsize,
    peak: AtomicUsize,
}
impl Counts {
    pub const fn new() -> Self {
        Self {
            live: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
        }
    }
    fn add(&self, n: usize) {
        let live = self.live.fetch_add(n, Ordering::Relaxed) + n;
        self.peak.fetch_max(live, Ordering::Relaxed);
    }
    fn remove(&self, n: usize) {
        self.live.fetch_sub(n, Ordering::Relaxed);
    }
    pub fn live(&self) -> usize {
        self.live.load(Ordering::Relaxed)
    }
    pub fn peak(&self) -> usize {
        self.peak.load(Ordering::Relaxed)
    }
    pub fn reset_peak(&self) {
        self.peak.store(self.live(), Ordering::Relaxed);
    }
}
pub struct Meter<'a>(pub &'a Counts);
impl Meter<'_> {
    pub unsafe fn realloc_using(
        &self,
        p: *mut u8,
        layout: Layout,
        size: usize,
        resize: impl FnOnce(*mut u8, Layout, usize) -> *mut u8,
    ) -> *mut u8 {
        let result = resize(p, layout, size);
        if !result.is_null() {
            if size >= layout.size() {
                self.0.add(size - layout.size());
            } else {
                self.0.remove(layout.size() - size);
            }
        }
        result
    }
}
unsafe impl GlobalAlloc for Meter<'_> {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            self.0.add(layout.size());
        }
        p
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(layout) };
        if !p.is_null() {
            self.0.add(layout.size());
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        unsafe { System.dealloc(p, layout) };
        self.0.remove(layout.size());
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        unsafe { self.realloc_using(p, layout, size, |p, l, s| System.realloc(p, l, s)) }
    }
}
