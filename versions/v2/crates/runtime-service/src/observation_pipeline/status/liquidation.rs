//! Optional operator encoding over cached state; no market calculation.
use std::fmt::Write;
use v2_market_observation::{
    LimitationSet,
    liquidation::{LiquidationObservationSnapshot, LiquidationRateBasis},
};
use v2_runtime_core::MeasurementUnit;

pub(super) fn append_section(
    output: &mut String,
    snapshot: &LiquidationObservationSnapshot,
    published_at_us: u64,
    revision: u64,
    fingerprint: u64,
) -> Option<()> {
    if !snapshot.is_valid()
        || snapshot.settings_revision != revision
        || snapshot.settings_fingerprint != fingerprint
    {
        return None;
    }
    let v = &snapshot.window;
    let basis = match v.rate_basis {
        LiquidationRateBasis::ReceivedSnapshotSpan => "received_snapshot_span",
    };
    write!(
        output,
        ";liq1,1,{revision},{fingerprint},{published_at_us},{},{},{basis},{},{},{},{}",
        snapshot.owner_generation,
        v.formula_version,
        MeasurementUnit::QuoteAmount.code(),
        MeasurementUnit::QuotePerSecond.code(),
        v.window_us,
        v.assessed_at_us,
    )
    .ok()?;
    for time in [
        v.first_receive_time_us,
        v.last_receive_time_us,
        v.last_input_receive_time_us,
    ] {
        optional(output, time)?;
    }
    write!(
        output,
        ",{},{},{},{}",
        v.covered_span_us,
        v.retained_samples,
        v.availability.code(),
        bits(v.limitations)
    )
    .ok()?;
    if let Some(source) = v.source {
        write!(
            output,
            ",1,{},{},{},{},{},{},{},{}",
            source.venue.code(),
            source.market_family.code(),
            source.pair.as_str(),
            source.route.code(),
            source.provenance.code(),
            source.source_generation,
            source.settings_revision,
            source.settings_fingerprint
        )
        .ok()?;
    } else {
        output.push_str(",0,0,0,-,0,0,0,0,0");
    }
    for side in &v.sides {
        write!(output, ",{},{}", side.side.code(), side.samples).ok()?;
        optional(output, side.notional.map(f64::to_bits))?;
        optional(output, side.intensity.map(f64::to_bits))?;
        write!(output, ",{}", bits(side.limitations)).ok()?;
    }
    if let Some(last) = snapshot.latest {
        let d = last.details;
        write!(
            output,
            ",1,{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            bits(last.limitations),
            last.sample.provider_sequence,
            last.sample.event_time_us,
            last.sample.receive_time_us,
            d.instrument.as_str(),
            d.side.code(),
            d.status.code(),
            d.quantity_unit.code(),
            d.order_price.to_bits(),
            d.average_price.to_bits(),
            d.original_quantity.to_bits(),
            d.last_filled_quantity.to_bits(),
            d.filled_quantity.to_bits(),
            d.trade_time_us
        )
        .ok()?;
    } else {
        output.push_str(",0,0,0,0,0,-,0,0,0,0,0,0,0,0,0");
    }
    for time in [
        snapshot.latest.map(|last| last.sample.receive_time_us),
        v.last_input_receive_time_us,
        (v.assessed_at_us != 0).then_some(v.assessed_at_us),
    ] {
        optional(
            output,
            time.and_then(|time| published_at_us.checked_sub(time)),
        )?;
    }
    Some(())
}

fn optional(output: &mut String, value: Option<u64>) -> Option<()> {
    match value {
        Some(value) => write!(output, ",{value}").ok()?,
        None => output.push_str(",-"),
    }
    Some(())
}

fn bits(value: LimitationSet) -> u64 {
    value
        .iter()
        .fold(0, |bits, code| bits | (1_u64 << (code.code() - 1)))
}
