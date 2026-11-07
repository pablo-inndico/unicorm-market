use v2_market_observation::{
    MarketFamily, PairIdentity, RpiDepthGridEndpoint, RpiDepthGridFilter, RpiDepthGridProvenance,
};

use super::cursor::{RpiCursor, push_u16, push_u64};

pub(super) fn encode_grid_provenance(
    output: &mut Vec<u8>,
    value: RpiDepthGridProvenance,
) -> Result<(), String> {
    push_u16(output, value.endpoint.code());
    push_u16(output, value.market_family.code());
    let symbol = value.symbol.as_str().as_bytes();
    output.push(u8::try_from(symbol.len()).map_err(|_| "RPI metadata symbol too long")?);
    output.extend_from_slice(symbol);
    push_u16(output, value.price_filter.code());
    push_u16(output, value.quantity_filter.code());
    push_u64(output, value.metadata_fetch_time_us);
    push_u64(output, value.source_generation);
    Ok(())
}

pub(super) fn decode_grid_provenance(
    cursor: &mut RpiCursor<'_>,
) -> Result<RpiDepthGridProvenance, String> {
    let endpoint = RpiDepthGridEndpoint::from_code(cursor.u16()?)
        .ok_or_else(|| "unknown RPI grid endpoint".to_owned())?;
    let market_family = MarketFamily::from_code(cursor.u16()?)
        .map_err(|_| "unknown RPI grid market family".to_owned())?;
    let symbol =
        PairIdentity::new(cursor.text()?).map_err(|_| "invalid RPI metadata symbol".to_owned())?;
    let price_filter = RpiDepthGridFilter::from_code(cursor.u16()?)
        .ok_or_else(|| "unknown RPI price filter".to_owned())?;
    let quantity_filter = RpiDepthGridFilter::from_code(cursor.u16()?)
        .ok_or_else(|| "unknown RPI quantity filter".to_owned())?;
    Ok(RpiDepthGridProvenance {
        endpoint,
        market_family,
        symbol,
        price_filter,
        quantity_filter,
        metadata_fetch_time_us: cursor.u64()?,
        source_generation: cursor.u64()?,
    })
}
