//! Resting depth of both sides at two consecutive observations.
use crate::units::BaseQuantity;

/// Depth of each side before and after, in base units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DepthChange {
    pub bid_before_base: BaseQuantity,
    pub bid_after_base: BaseQuantity,
    pub ask_before_base: BaseQuantity,
    pub ask_after_base: BaseQuantity,
}

impl DepthChange {
    /// Whether the four amounts are finite and not negative.
    pub(crate) fn is_valid(&self) -> bool {
        [
            self.bid_before_base,
            self.bid_after_base,
            self.ask_before_base,
            self.ask_after_base,
        ]
        .iter()
        .all(|depth| depth.is_finite() && *depth >= 0.0)
    }

    /// The same change with the two sides exchanged.
    #[must_use]
    pub fn mirrored(&self) -> Self {
        Self {
            bid_before_base: self.ask_before_base,
            bid_after_base: self.ask_after_base,
            ask_before_base: self.bid_before_base,
            ask_after_base: self.bid_after_base,
        }
    }
}

#[cfg(test)]
mod spec {
    use super::*;

    fn change(bid_before_base: f64, bid_after_base: f64) -> DepthChange {
        DepthChange {
            bid_before_base,
            bid_after_base,
            ask_before_base: 7.0,
            ask_after_base: 3.0,
        }
    }

    #[test]
    fn a_mirrored_change_exchanges_the_sides_and_mirrors_back() {
        let mirrored = change(10.0, 12.0).mirrored();
        assert_eq!(mirrored.ask_before_base, 10.0);
        assert_eq!(mirrored.ask_after_base, 12.0);
        assert_eq!(mirrored.bid_after_base, 3.0);
        assert_eq!(mirrored.mirrored(), change(10.0, 12.0));
    }

    #[test]
    fn negative_or_non_finite_depth_is_not_valid() {
        assert!(change(10.0, 0.0).is_valid());
        assert!(!change(-1.0, 2.0).is_valid());
        assert!(!change(1.0, f64::NAN).is_valid());
    }
}
