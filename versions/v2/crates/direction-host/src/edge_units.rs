//! The one place where a canonical `runtime-core` unit becomes the local
//! unit of the same name in `entry-signals`. Each crossing is the identity
//! and is pinned as such by a test; nothing else in the host converts.
use v2_entry_signals::units as local;
use v2_runtime_core as canonical;

pub fn price(value: canonical::PriceQuotePerBase) -> local::PriceQuotePerBase {
    value
}
pub fn base(value: canonical::BaseQuantity) -> local::BaseQuantity {
    value
}
pub fn quote(value: canonical::QuoteAmount) -> local::QuoteAmount {
    value
}
pub fn bps(value: canonical::BasisPoints) -> local::BasisPoints {
    value
}
pub fn ratio(value: canonical::Ratio) -> local::Ratio {
    value
}
pub fn fraction(value: canonical::Fraction) -> local::Fraction {
    value
}
pub fn instant(value: canonical::UnixMicros) -> local::UnixMicros {
    value
}
pub fn duration(value: canonical::DurationMicros) -> local::DurationMicros {
    value
}
