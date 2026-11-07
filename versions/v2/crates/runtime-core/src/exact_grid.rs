use std::fmt;

use crate::{BaseQuantity, BookLevel, PriceQuotePerBase};

/// Version of the exact decimal-grid contract shared by live and replay paths.
pub const INSTRUMENT_GRID_SCHEMA_VERSION: u16 = 1;

const DECIMAL_SCALE: u32 = 8;
const DECIMAL_FACTOR: i64 = 100_000_000;

/// Exact exchange-aligned price identity.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct PriceTicks(pub i64);

/// Exact exchange-aligned quantity identity.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct QuantityLots(pub i64);

/// One exchange-aligned book level used by normalized depth events.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExactBookLevel {
    pub price: PriceTicks,
    pub quantity: QuantityLots,
}

/// Decimal increments required to map exchange text onto exact ticks and lots.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InstrumentGrid {
    pub schema_version: u16,
    pub decimal_scale: u32,
    pub tick_size_units: i64,
    pub lot_size_units: i64,
}

impl InstrumentGrid {
    pub fn validate(self) -> Result<Self, GridError> {
        if self.schema_version != INSTRUMENT_GRID_SCHEMA_VERSION {
            return Err(GridError::UnsupportedSchema);
        }
        if self.decimal_scale != DECIMAL_SCALE {
            return Err(GridError::UnsupportedScale);
        }
        if self.tick_size_units <= 0 || self.lot_size_units <= 0 {
            return Err(GridError::NonPositiveIncrement);
        }
        Ok(self)
    }

    /// Builds a grid from exact decimal tick-size and lot-size strings.
    pub fn from_increments(tick_size: &str, lot_size: &str) -> Result<Self, GridError> {
        let tick_size_units = parse_decimal_units(tick_size)?;
        let lot_size_units = parse_decimal_units(lot_size)?;
        if tick_size_units <= 0 || lot_size_units <= 0 {
            return Err(GridError::NonPositiveIncrement);
        }
        Ok(Self {
            schema_version: INSTRUMENT_GRID_SCHEMA_VERSION,
            decimal_scale: DECIMAL_SCALE,
            tick_size_units,
            lot_size_units,
        })
    }

    /// Compatibility grid for deterministic fixtures with at most eight decimals.
    #[must_use]
    pub const fn decimal_atoms() -> Self {
        Self {
            schema_version: INSTRUMENT_GRID_SCHEMA_VERSION,
            decimal_scale: DECIMAL_SCALE,
            tick_size_units: 1,
            lot_size_units: 1,
        }
    }

    pub fn parse_level(&self, price: &str, quantity: &str) -> Result<BookLevel, GridError> {
        let exact = self.parse_exact_level(price, quantity)?;
        Ok(self.level(exact.price, exact.quantity))
    }

    /// Parses exchange decimal text once into canonical tick/lot identity.
    pub fn parse_exact_level(
        &self,
        price: &str,
        quantity: &str,
    ) -> Result<ExactBookLevel, GridError> {
        let price_units = parse_decimal_units(price)?;
        let quantity_units = parse_decimal_units(quantity)?;
        let price = self.price_ticks(price_units)?;
        let quantity = self.quantity_lots(quantity_units)?;
        if price.0 <= 0 || quantity.0 < 0 {
            return Err(GridError::InvalidLevel);
        }
        Ok(ExactBookLevel { price, quantity })
    }

    pub fn exact_identity(
        &self,
        level: BookLevel,
    ) -> Result<(PriceTicks, QuantityLots), GridError> {
        let exact = self.normalize_level(level)?;
        Ok((exact.price, exact.quantity))
    }

    pub(crate) fn normalize_level(&self, level: BookLevel) -> Result<ExactLevel, GridError> {
        if !level.price.is_finite() || !level.quantity.is_finite() {
            return Err(GridError::NonFinite);
        }
        let price_units = finite_to_units(level.price)?;
        let quantity_units = finite_to_units(level.quantity)?;
        let normalized = self.level_from_units(price_units, quantity_units)?;
        Ok(ExactLevel {
            price: self.price_ticks(price_units)?,
            quantity: self.quantity_lots(quantity_units)?,
            display: normalized,
        })
    }

    #[must_use]
    pub fn level(&self, price: PriceTicks, quantity: QuantityLots) -> BookLevel {
        BookLevel {
            price: price.0 as f64 * self.tick_size_units as f64 / DECIMAL_FACTOR as f64,
            quantity: quantity.0 as f64 * self.lot_size_units as f64 / DECIMAL_FACTOR as f64,
        }
    }

    fn level_from_units(
        &self,
        price_units: i64,
        quantity_units: i64,
    ) -> Result<BookLevel, GridError> {
        let price = self.price_ticks(price_units)?;
        let quantity = self.quantity_lots(quantity_units)?;
        if price.0 <= 0 || quantity.0 < 0 {
            return Err(GridError::InvalidLevel);
        }
        Ok(self.level(price, quantity))
    }

    fn price_ticks(&self, units: i64) -> Result<PriceTicks, GridError> {
        exact_division(units, self.tick_size_units)
            .map(PriceTicks)
            .ok_or(GridError::OffGridPrice)
    }

    fn quantity_lots(&self, units: i64) -> Result<QuantityLots, GridError> {
        exact_division(units, self.lot_size_units)
            .map(QuantityLots)
            .ok_or(GridError::OffGridQuantity)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ExactLevel {
    pub price: PriceTicks,
    pub quantity: QuantityLots,
    pub display: BookLevel,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GridError {
    InvalidDecimal,
    TooManyDecimals,
    Overflow,
    NonFinite,
    NonPositiveIncrement,
    OffGridPrice,
    OffGridQuantity,
    InvalidLevel,
    UnsupportedSchema,
    UnsupportedScale,
}

impl fmt::Display for GridError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{self:?}")
    }
}

fn exact_division(value: i64, increment: i64) -> Option<i64> {
    (increment > 0 && value % increment == 0).then_some(value / increment)
}

fn finite_to_units(value: f64) -> Result<i64, GridError> {
    let scaled = value * DECIMAL_FACTOR as f64;
    if !scaled.is_finite() || scaled.abs() > i64::MAX as f64 {
        return Err(GridError::Overflow);
    }
    let rounded = scaled.round();
    if (scaled - rounded).abs() > 1e-5 {
        return Err(GridError::TooManyDecimals);
    }
    Ok(rounded as i64)
}

fn parse_decimal_units(value: &str) -> Result<i64, GridError> {
    let value = value.trim();
    if value.is_empty() || value.starts_with('-') || value.contains(['e', 'E', '+']) {
        return Err(GridError::InvalidDecimal);
    }
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    if whole.is_empty() || fraction.len() > DECIMAL_SCALE as usize {
        return Err(GridError::TooManyDecimals);
    }
    if !whole.bytes().all(|byte| byte.is_ascii_digit())
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(GridError::InvalidDecimal);
    }
    let whole = whole.parse::<i64>().map_err(|_| GridError::Overflow)?;
    let fraction = if fraction.is_empty() {
        0
    } else {
        fraction.parse::<i64>().map_err(|_| GridError::Overflow)?
    };
    let padding = 10_i64.pow(DECIMAL_SCALE - fraction_digits(value));
    whole
        .checked_mul(DECIMAL_FACTOR)
        .and_then(|base| base.checked_add(fraction.checked_mul(padding)?))
        .ok_or(GridError::Overflow)
}

fn fraction_digits(value: &str) -> u32 {
    value
        .split_once('.')
        .map_or(0, |(_, value)| value.len() as u32)
}

#[allow(dead_code)]
fn _measurement_type_proof(price: PriceQuotePerBase, quantity: BaseQuantity) -> BookLevel {
    BookLevel { price, quantity }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimal_grid_rejects_silent_rounding() {
        let grid = InstrumentGrid::from_increments("0.10", "0.001").unwrap();
        assert!(grid.parse_level("100.20", "0.003").is_ok());
        assert_eq!(
            grid.parse_level("100.21", "0.003"),
            Err(GridError::OffGridPrice)
        );
        assert_eq!(
            grid.parse_level("100.20", "0.0031"),
            Err(GridError::OffGridQuantity)
        );
    }

    #[test]
    fn exact_round_trip_preserves_ticks_and_lots() {
        let grid = InstrumentGrid::from_increments("0.10", "0.001").unwrap();
        let level = grid.parse_level("100.20", "0.003").unwrap();
        let exact = grid.normalize_level(level).unwrap();
        assert_eq!(exact.price, PriceTicks(1_002));
        assert_eq!(exact.quantity, QuantityLots(3));
        assert_eq!(grid.level(exact.price, exact.quantity), level);
    }

    #[test]
    fn replay_grid_rejects_unknown_schema_scale_and_non_positive_increments() {
        let valid = InstrumentGrid::decimal_atoms();
        assert_eq!(valid.validate(), Ok(valid));
        assert_eq!(
            InstrumentGrid {
                schema_version: 2,
                ..valid
            }
            .validate(),
            Err(GridError::UnsupportedSchema)
        );
        assert_eq!(
            InstrumentGrid {
                decimal_scale: 6,
                ..valid
            }
            .validate(),
            Err(GridError::UnsupportedScale)
        );
        assert_eq!(
            InstrumentGrid {
                tick_size_units: 0,
                ..valid
            }
            .validate(),
            Err(GridError::NonPositiveIncrement)
        );
    }

    #[test]
    fn high_notional_exchange_level_keeps_exact_identity_before_display() {
        let grid = InstrumentGrid::from_increments("0.10", "0.001").unwrap();
        let exact = grid.parse_exact_level("84447.10", "12.345").unwrap();
        assert_eq!(exact.price, PriceTicks(844_471));
        assert_eq!(exact.quantity, QuantityLots(12_345));
        assert_eq!(grid.level(exact.price, exact.quantity).price, 84_447.1);
    }
}
