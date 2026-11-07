//! Canonical units and checked conversions for V2 quantitative boundaries.

/// Version of the internal measurement vocabulary and conversion semantics.
pub const INTERNAL_MEASUREMENT_SCHEMA_VERSION: u32 = 1;
pub const MICROS_PER_MILLISECOND: u64 = 1_000;
pub const MICROS_PER_SECOND: u64 = 1_000_000;

/// Unix wall-clock timestamp expressed in microseconds.
pub type UnixMicros = u64;
/// Non-negative elapsed duration expressed in microseconds.
pub type DurationMicros = u64;
/// Price expressed as quote asset per one base asset.
pub type PriceQuotePerBase = f64;
/// Quantity expressed in units of the base asset.
pub type BaseQuantity = f64;
/// Cash, notional, or depth expressed in units of the quote asset.
pub type QuoteAmount = f64;
/// Nonnegative quote-asset amount per elapsed second.
pub type QuoteAmountPerSecond = f64;
/// Relative movement or cost expressed in basis points.
pub type BasisPoints = f64;
/// Unitless value whose definition declares its domain.
pub type Ratio = f64;
/// Unitless value constrained to the inclusive range `[0, 1]`.
pub type Fraction = f64;
/// Dimensionless leverage multiple, for example `2.0` for 2x.
pub type LeverageMultiple = f64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MeasurementError {
    NonFinite,
    NonPositive,
    OutOfRange,
    Overflow,
    UnknownUnit,
    ZeroWindow,
}

/// Closed unit vocabulary carried by evidence, wire, datasets, and the TUI.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MeasurementUnit {
    UnixMicroseconds,
    Microseconds,
    BasisPoints,
    Fraction,
    Ratio,
    QuotePerBase,
    BaseQuantity,
    QuoteAmount,
    Events,
    EventsPerSecond,
    QuotePerSecond,
    Count,
    Snapshots,
}

impl MeasurementUnit {
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::UnixMicroseconds => "unix_microseconds",
            Self::Microseconds => "microseconds",
            Self::BasisPoints => "bps",
            Self::Fraction => "fraction",
            Self::Ratio => "ratio",
            Self::QuotePerBase => "quote_per_base",
            Self::BaseQuantity => "base",
            Self::QuoteAmount => "quote",
            Self::Events => "events",
            Self::EventsPerSecond => "events_per_second",
            Self::QuotePerSecond => "quote_per_second",
            Self::Count => "count",
            Self::Snapshots => "snapshots",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::UnixMicroseconds => "unix µs",
            Self::Microseconds => "µs",
            Self::BasisPoints => "bps",
            Self::Fraction => "fraction",
            Self::Ratio => "ratio",
            Self::QuotePerBase => "quote/base",
            Self::BaseQuantity => "base",
            Self::QuoteAmount => "quote",
            Self::Events => "events",
            Self::EventsPerSecond => "events/s",
            Self::QuotePerSecond => "quote/s",
            Self::Count => "count",
            Self::Snapshots => "snapshots",
        }
    }

    pub fn from_code(value: &str) -> Result<Self, MeasurementError> {
        match value {
            "unix_microseconds" => Ok(Self::UnixMicroseconds),
            "microseconds" => Ok(Self::Microseconds),
            "bps" => Ok(Self::BasisPoints),
            "fraction" => Ok(Self::Fraction),
            "ratio" => Ok(Self::Ratio),
            "quote_per_base" => Ok(Self::QuotePerBase),
            "base" => Ok(Self::BaseQuantity),
            "quote" => Ok(Self::QuoteAmount),
            "events" => Ok(Self::Events),
            "events_per_second" => Ok(Self::EventsPerSecond),
            "quote_per_second" => Ok(Self::QuotePerSecond),
            "count" => Ok(Self::Count),
            "snapshots" => Ok(Self::Snapshots),
            _ => Err(MeasurementError::UnknownUnit),
        }
    }
}

pub fn seconds_to_micros(value: u64) -> Result<DurationMicros, MeasurementError> {
    value
        .checked_mul(MICROS_PER_SECOND)
        .ok_or(MeasurementError::Overflow)
}

pub fn millis_to_micros(value: u64) -> Result<DurationMicros, MeasurementError> {
    value
        .checked_mul(MICROS_PER_MILLISECOND)
        .ok_or(MeasurementError::Overflow)
}

pub fn fraction_to_bps(value: Fraction) -> Result<BasisPoints, MeasurementError> {
    validate_fraction(value)?;
    Ok(value * 10_000.0)
}

/// Rejects nonfinite input or an unrepresentable scaled result.
pub fn ratio_to_bps(value: Ratio) -> Result<BasisPoints, MeasurementError> {
    validate_finite(value)?;
    let result = value * 10_000.0;
    validate_finite(result)?;
    Ok(result)
}

pub fn bps_to_fraction(value: BasisPoints) -> Result<Fraction, MeasurementError> {
    validate_finite(value)?;
    Ok(value / 10_000.0)
}

pub fn bps_to_percent(value: BasisPoints) -> Result<f64, MeasurementError> {
    validate_finite(value)?;
    Ok(value / 100.0)
}

/// Presentation conversion; rejects nonfinite input or scaled output.
pub fn ratio_to_percent(value: Ratio) -> Result<f64, MeasurementError> {
    validate_finite(value)?;
    let result = value * 100.0;
    validate_finite(result)?;
    Ok(result)
}

#[must_use]
pub fn micros_to_seconds(value: DurationMicros) -> f64 {
    value as f64 / MICROS_PER_SECOND as f64
}

/// Checked nonnegative quote rate; the caller declares the exposure basis.
pub fn quote_amount_per_second(
    amount: QuoteAmount,
    span_us: DurationMicros,
) -> Result<QuoteAmountPerSecond, MeasurementError> {
    validate_non_negative(amount)?;
    if span_us == 0 {
        return Err(MeasurementError::ZeroWindow);
    }
    let rate = amount / micros_to_seconds(span_us);
    validate_finite(rate)?;
    Ok(rate)
}

#[must_use]
pub const fn micros_to_millis_floor(value: DurationMicros) -> u64 {
    value / MICROS_PER_MILLISECOND
}

#[must_use]
pub const fn micros_to_seconds_floor(value: DurationMicros) -> u64 {
    value / MICROS_PER_SECOND
}

/// Positive finite prices must also produce a finite relative result.
pub fn relative_change_bps(
    current: PriceQuotePerBase,
    reference: PriceQuotePerBase,
) -> Result<BasisPoints, MeasurementError> {
    validate_positive(current)?;
    validate_positive(reference)?;
    let result = (current / reference - 1.0) * 10_000.0;
    validate_finite(result)?;
    Ok(result)
}

pub fn spread_bps(
    bid: PriceQuotePerBase,
    ask: PriceQuotePerBase,
) -> Result<BasisPoints, MeasurementError> {
    validate_positive(bid)?;
    validate_positive(ask)?;
    if ask < bid {
        return Err(MeasurementError::OutOfRange);
    }
    let mid = (bid + ask) / 2.0;
    Ok((ask - bid) / mid * 10_000.0)
}

pub fn quote_notional(
    price: PriceQuotePerBase,
    quantity: BaseQuantity,
) -> Result<QuoteAmount, MeasurementError> {
    validate_positive(price)?;
    validate_non_negative(quantity)?;
    let value = price * quantity;
    validate_finite(value)?;
    Ok(value)
}

pub fn coverage_bps(
    observed: DurationMicros,
    window: DurationMicros,
) -> Result<u64, MeasurementError> {
    if window == 0 {
        return Err(MeasurementError::ZeroWindow);
    }
    Ok(observed.min(window).saturating_mul(10_000) / window)
}

pub fn validate_fraction(value: Fraction) -> Result<(), MeasurementError> {
    validate_finite(value)?;
    if !(0.0..=1.0).contains(&value) {
        return Err(MeasurementError::OutOfRange);
    }
    Ok(())
}

pub fn validate_ratio(value: Ratio) -> Result<(), MeasurementError> {
    validate_finite(value)?;
    if !(-1.0..=1.0).contains(&value) {
        return Err(MeasurementError::OutOfRange);
    }
    Ok(())
}

pub fn validate_positive(value: f64) -> Result<(), MeasurementError> {
    validate_finite(value)?;
    if value <= 0.0 {
        return Err(MeasurementError::NonPositive);
    }
    Ok(())
}

pub fn validate_non_negative(value: f64) -> Result<(), MeasurementError> {
    validate_finite(value)?;
    if value < 0.0 {
        return Err(MeasurementError::OutOfRange);
    }
    Ok(())
}

pub fn validate_finite(value: f64) -> Result<(), MeasurementError> {
    if value.is_finite() {
        Ok(())
    } else {
        Err(MeasurementError::NonFinite)
    }
}
