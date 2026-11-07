use crate::operator_wire_values::*;
use crate::{MarketVisualSnapshot, seconds_to_micros};

const CANONICAL_FIELD_COUNT: usize = 219;
const INTEGRITY_FIELD_COUNT: usize = 244;
const INTEGRITY_V2_FIELD_COUNT: usize = 245;
const SETTINGS_CONTROL_FIELD_COUNT: usize = 257;

pub(crate) fn push_market_visual(fields: &mut Vec<String>, value: &MarketVisualSnapshot) {
    fields.extend([
        value.schema_version.to_string(),
        value.revision.to_string(),
        value.source_timestamp_us.to_string(),
        clean(&value.source),
        value.source_age_us.to_string(),
        clean(&value.reason),
        value.book_validity.to_string(),
        value.last_sequence.to_string(),
        value.reference_window_us.to_string(),
        option_number(value.last_trade_price),
        option_number(value.mark_price),
        option_number(value.mid_price),
        option_number(value.microprice),
        option_number(value.price_change_bps),
        option_number(value.spread_bps),
        option_number(value.depth_imbalance),
        option_number(value.realized_volatility_bps),
        encode_levels(&value.bids),
        encode_levels(&value.asks),
        encode_series(&value.price_series),
    ]);
}

pub(crate) fn market_visual(fields: &[&str]) -> Result<MarketVisualSnapshot, String> {
    Ok(MarketVisualSnapshot {
        schema_version: integer(fields, 69)? as u32,
        revision: integer(fields, 70)?,
        source_timestamp_us: integer(fields, 71)?,
        source: fields[72].to_owned(),
        source_age_us: integer(fields, 73)?,
        reason: fields[74].to_owned(),
        book_validity: validity(fields[75])?,
        last_sequence: integer(fields, 76)?,
        reference_window_us: canonical_duration(fields, 77)?,
        last_trade_price: optional_number(fields[78])?,
        mark_price: optional_number(fields[79])?,
        mid_price: optional_number(fields[80])?,
        microprice: optional_number(fields[81])?,
        price_change_bps: optional_number(fields[82])?,
        spread_bps: optional_number(fields[83])?,
        depth_imbalance: optional_number(fields[84])?,
        realized_volatility_bps: optional_number(fields[85])?,
        bids: decode_levels(fields[86])?,
        asks: decode_levels(fields[87])?,
        price_series: decode_series(fields[88])?,
    })
}

pub(crate) fn canonical_duration(fields: &[&str], index: usize) -> Result<u64, String> {
    let value = integer(fields, index)?;
    if matches!(
        fields.len(),
        CANONICAL_FIELD_COUNT
            | INTEGRITY_FIELD_COUNT
            | INTEGRITY_V2_FIELD_COUNT
            | SETTINGS_CONTROL_FIELD_COUNT
    ) {
        Ok(value)
    } else {
        seconds_to_micros(value).map_err(|_| "legacy duration overflow".to_owned())
    }
}
