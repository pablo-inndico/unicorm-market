//! Units of measure of the directional evidence.
//!
//! This crate may not depend on `runtime-core`, so it names its units here,
//! in one module, with the SAME names and meaning as the canonical ones of
//! `runtime-core::measurement`. Every alias is the same underlying number
//! as its canonical twin, so a value crosses the edge unchanged; the host
//! (`direction-host`) pins that identity in a test. A public field of this
//! crate that holds a real number carries one of these names.

/// Price of one base unit in quote currency.
pub type PriceQuotePerBase = f64;
/// Amount of the base asset (contracts of a linear perpetual included).
pub type BaseQuantity = f64;
/// Amount of the quote asset.
pub type QuoteAmount = f64;
/// Basis points: one part in ten thousand.
pub type BasisPoints = f64;
/// Signed, dimensionless proportion; `[-1, 1]` where the field says so.
pub type Ratio = f64;
/// Unsigned proportion in `[0, 1]`.
pub type Fraction = f64;
/// Instant in microseconds since the Unix epoch.
pub type UnixMicros = u64;
/// Duration in microseconds.
pub type DurationMicros = u64;
/// Events per second. Local to this crate: the canonical module has no
/// rate of events, only of quote amount.
pub type EventsPerSecond = f64;
