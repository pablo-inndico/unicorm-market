use super::super::cursor::RecordCursor;
use v2_market_observation::liquidation::*;

pub(super) fn encode(output: &mut Vec<u8>, v: LiquidationDetails) {
    output.extend([
        12,
        1,
        v.side.code(),
        v.status.code(),
        v.quantity_unit.code(),
    ]);
    let symbol = v.instrument.as_str().as_bytes();
    output.push(symbol.len() as u8);
    output.extend_from_slice(symbol);
    for n in [
        v.order_price,
        v.average_price,
        v.original_quantity,
        v.last_filled_quantity,
        v.filled_quantity,
    ] {
        super::push_f64(output, n);
    }
    super::push_u64(output, v.trade_time_us);
}
pub(super) fn decode(c: &mut RecordCursor<'_>) -> Result<LiquidationDetails, String> {
    if c.u8()? != 1 {
        return Err("unsupported liquidation payload schema".to_owned());
    }
    let side = LiquidationOrderSide::from_code(c.u8()?).map_err(|_| "invalid liquidation side")?;
    let status =
        LiquidationOrderStatus::from_code(c.u8()?).map_err(|_| "invalid liquidation status")?;
    let quantity_unit =
        LiquidationQuantityUnit::from_code(c.u8()?).map_err(|_| "invalid liquidation unit")?;
    let instrument =
        LiquidationInstrument::new(c.text()?).map_err(|_| "invalid liquidation instrument")?;
    Ok(LiquidationDetails {
        instrument,
        side,
        status,
        quantity_unit,
        order_price: c.f64()?,
        average_price: c.f64()?,
        original_quantity: c.f64()?,
        last_filled_quantity: c.f64()?,
        filled_quantity: c.f64()?,
        trade_time_us: c.u64()?,
    })
}
#[cfg(test)]
#[path = "liquidation_spec.rs"]
mod spec;
