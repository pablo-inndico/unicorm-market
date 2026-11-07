pub(super) struct RpiCursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}

pub(super) fn push_u16(output: &mut Vec<u8>, value: u16) {
    output.extend(value.to_le_bytes());
}

pub(super) fn push_u32(output: &mut Vec<u8>, value: u32) {
    output.extend(value.to_le_bytes());
}

pub(super) fn push_u64(output: &mut Vec<u8>, value: u64) {
    output.extend(value.to_le_bytes());
}

pub(super) fn push_i64(output: &mut Vec<u8>, value: i64) {
    output.extend(value.to_le_bytes());
}

pub(super) fn push_option_u64(output: &mut Vec<u8>, value: Option<u64>) {
    output.push(u8::from(value.is_some()));
    push_u64(output, value.unwrap_or_default());
}

pub(super) fn encode_identity(output: &mut Vec<u8>, value: SourceIdentity) -> Result<(), String> {
    for code in [
        value.venue.code(),
        value.market_family.code(),
        value.route.code(),
        value.provenance.code(),
    ] {
        push_u16(output, code);
    }
    let pair = value.pair.as_str().as_bytes();
    output.push(u8::try_from(pair.len()).map_err(|_| "RPI pair too long")?);
    output.extend_from_slice(pair);
    for number in [
        value.source_generation,
        value.settings_revision,
        value.settings_fingerprint,
    ] {
        push_u64(output, number);
    }
    Ok(())
}

pub(super) fn decode_identity(cursor: &mut RpiCursor<'_>) -> Result<SourceIdentity, String> {
    let code_error = |_| "invalid RPI identity code".to_owned();
    let venue = VenueId::from_code(cursor.u16()?).map_err(code_error)?;
    let family = MarketFamily::from_code(cursor.u16()?).map_err(code_error)?;
    let route = SourceRoute::from_code(cursor.u16()?).map_err(code_error)?;
    let provenance = IdentityProvenance::from_code(cursor.u16()?).map_err(code_error)?;
    let pair = PairIdentity::new(cursor.text()?).map_err(code_error)?;
    Ok(SourceIdentity::new(
        venue,
        family,
        pair,
        route,
        provenance,
        cursor.u64()?,
        cursor.u64()?,
        cursor.u64()?,
    ))
}

pub(super) fn encode_snapshot(
    output: &mut Vec<u8>,
    value: &RpiDepthSnapshot,
) -> Result<(), String> {
    for number in [
        value.last_update_id,
        value.event_time_us,
        value.transaction_time_us,
        value.transport_receive_time_us,
        value.admission_time_us,
        value.apply_ordinal,
    ] {
        push_u64(output, number);
    }
    encode_grid(output, value.grid);
    encode_grid_provenance(
        output,
        value
            .grid_provenance
            .ok_or_else(|| "new RPI snapshot requires grid provenance".to_owned())?,
    )?;
    output.push(u8::from(value.provider_hides_crossed_levels));
    encode_levels(output, &value.bids)?;
    encode_levels(output, &value.asks)
}

pub(super) fn decode_snapshot(
    cursor: &mut RpiCursor<'_>,
    identity: SourceIdentity,
    with_provenance: bool,
) -> Result<RpiDepthSnapshot, String> {
    let last_update_id = cursor.u64()?;
    let event_time_us = cursor.u64()?;
    let transaction_time_us = cursor.u64()?;
    let transport_receive_time_us = cursor.u64()?;
    let admission_time_us = cursor.u64()?;
    let apply_ordinal = cursor.u64()?;
    let grid = decode_grid(cursor)?;
    let grid_provenance = with_provenance
        .then(|| decode_grid_provenance(cursor))
        .transpose()?;
    Ok(RpiDepthSnapshot {
        identity,
        last_update_id,
        event_time_us,
        transaction_time_us,
        transport_receive_time_us,
        admission_time_us,
        apply_ordinal,
        grid,
        grid_provenance,
        provider_hides_crossed_levels: cursor.boolean()?,
        bids: decode_levels(cursor)?,
        asks: decode_levels(cursor)?,
    })
}

pub(super) fn encode_grid(output: &mut Vec<u8>, value: InstrumentGrid) {
    push_u16(output, value.schema_version);
    push_u32(output, value.decimal_scale);
    push_i64(output, value.tick_size_units);
    push_i64(output, value.lot_size_units);
}

pub(super) fn decode_grid(cursor: &mut RpiCursor<'_>) -> Result<InstrumentGrid, String> {
    Ok(InstrumentGrid {
        schema_version: cursor.u16()?,
        decimal_scale: cursor.u32()?,
        tick_size_units: cursor.i64()?,
        lot_size_units: cursor.i64()?,
    })
}

pub(super) fn encode_levels(output: &mut Vec<u8>, levels: &[ExactBookLevel]) -> Result<(), String> {
    push_u16(
        output,
        u16::try_from(levels.len()).map_err(|_| "too many RPI levels")?,
    );
    for level in levels {
        push_i64(output, level.price.0);
        push_i64(output, level.quantity.0);
    }
    Ok(())
}

pub(super) fn decode_levels(cursor: &mut RpiCursor<'_>) -> Result<Vec<ExactBookLevel>, String> {
    let count = usize::from(cursor.u16()?);
    if count > 2_000 {
        return Err("oversized RPI level array".to_owned());
    }
    let mut levels = Vec::with_capacity(count);
    for _ in 0..count {
        levels.push(ExactBookLevel {
            price: PriceTicks(cursor.i64()?),
            quantity: QuantityLots(cursor.i64()?),
        });
    }
    Ok(levels)
}

pub(super) fn encode_quality(
    output: &mut Vec<u8>,
    value: RpiDepthQualitySnapshot,
) -> Result<(), String> {
    output.push(super::validation::availability_code(value.availability));
    push_u64(output, value.source_generation);
    push_option_u64(output, value.freshness_age_us);
    output.push(u8::from(value.continuous));
    push_u32(
        output,
        u32::try_from(value.retained_bid_levels).map_err(|_| "RPI bid depth overflow")?,
    );
    push_u32(
        output,
        u32::try_from(value.retained_ask_levels).map_err(|_| "RPI ask depth overflow")?,
    );
    push_u16(output, value.bid_depth_coverage_bps);
    push_u16(output, value.ask_depth_coverage_bps);
    push_option_u64(output, value.join_skew_us);
    output.push(u8::from(value.join_ready));
    push_u64(output, value.recovery_count);
    output.push(u8::try_from(value.limitations.len()).map_err(|_| "too many limitations")?);
    for code in value.limitations.iter() {
        push_u16(output, code.code());
    }
    Ok(())
}

pub(super) fn decode_quality(
    cursor: &mut RpiCursor<'_>,
) -> Result<RpiDepthQualitySnapshot, String> {
    let availability = super::validation::availability_from_code(cursor.u8()?)?;
    let source_generation = cursor.u64()?;
    let freshness_age_us = cursor.option_u64()?;
    let continuous = cursor.boolean()?;
    let retained_bid_levels = cursor.u32()? as usize;
    let retained_ask_levels = cursor.u32()? as usize;
    let bid_depth_coverage_bps = cursor.u16()?;
    let ask_depth_coverage_bps = cursor.u16()?;
    let join_skew_us = cursor.option_u64()?;
    let join_ready = cursor.boolean()?;
    let recovery_count = cursor.u64()?;
    let count = usize::from(cursor.u8()?);
    let mut limitations = LimitationSet::default();
    for _ in 0..count {
        limitations.insert(
            LimitationCode::from_code(cursor.u16()?)
                .map_err(|error| format!("invalid RPI identity: {error:?}"))?,
        );
    }
    Ok(RpiDepthQualitySnapshot {
        availability,
        source_generation,
        freshness_age_us,
        continuous,
        retained_bid_levels,
        retained_ask_levels,
        bid_depth_coverage_bps,
        ask_depth_coverage_bps,
        join_skew_us,
        join_ready,
        recovery_count,
        limitations,
    })
}

impl<'a> RpiCursor<'a> {
    pub(super) const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    pub(super) fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.offset)
    }

    pub(super) fn take(&mut self, length: usize) -> Result<&'a [u8], String> {
        let end = self
            .offset
            .checked_add(length)
            .ok_or_else(|| "RPI record length overflow".to_owned())?;
        let value = self
            .bytes
            .get(self.offset..end)
            .ok_or_else(|| "truncated RPI record".to_owned())?;
        self.offset = end;
        Ok(value)
    }

    pub(super) fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    pub(super) fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }

    pub(super) fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    pub(super) fn u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    pub(super) fn i64(&mut self) -> Result<i64, String> {
        Ok(i64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    pub(super) fn boolean(&mut self) -> Result<bool, String> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err("invalid RPI boolean".to_owned()),
        }
    }

    pub(super) fn text(&mut self) -> Result<&'a str, String> {
        let length = usize::from(self.u8()?);
        std::str::from_utf8(self.take(length)?).map_err(|_| "invalid RPI text".to_owned())
    }

    pub(super) fn option_u64(&mut self) -> Result<Option<u64>, String> {
        let present = self.boolean()?;
        let value = self.u64()?;
        Ok(present.then_some(value))
    }
}
use super::cursor_provenance::{decode_grid_provenance, encode_grid_provenance};
use v2_market_observation::{
    IdentityProvenance, LimitationCode, LimitationSet, MarketFamily, PairIdentity,
    RpiDepthQualitySnapshot, RpiDepthSnapshot, SourceIdentity, SourceRoute, VenueId,
};
use v2_runtime_core::{ExactBookLevel, InstrumentGrid, PriceTicks, QuantityLots};
