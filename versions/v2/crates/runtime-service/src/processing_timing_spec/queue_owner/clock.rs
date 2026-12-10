//! Diagnostic CPU policy; wall stamps are always canonical mapper microseconds.
use super::{ClockDomain, Point, Stamp};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ClockMode {
    Full,
    WallOnly,
}
/// The injected closure is native CPU observation, never a wall-clock source.
pub(super) fn point_at(
    mode: ClockMode,
    at_us: u64,
    read_cpu: impl FnOnce() -> Option<u64>,
) -> Point {
    Point {
        stamp: Stamp {
            at_us,
            domain: ClockDomain::MapperMonotonic,
        },
        cpu_us: match mode {
            ClockMode::Full => read_cpu(),
            ClockMode::WallOnly => None,
        },
        thread: Some(std::thread::current().id()),
    }
}
