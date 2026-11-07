use crate::observation::cursor::RecordCursor;
use v2_market_observation::{liquidation::*, *};
use v2_runtime_core::MeasurementUnit;

pub(super) fn known(set: LimitationSet) -> bool {
    LimitationSet::from_codes(set.iter()) == set
}
pub(super) fn valid_view(v: &LiquidationWindowView) -> bool {
    if v.source.is_some_and(|s| {
        s.source_generation == 0 || s.provenance == IdentityProvenance::CompatibilityRoute
    }) {
        return false;
    }
    let blocked = v.limitations.iter().any(|code| {
        !matches!(
            code,
            LimitationCode::PartialProviderCoverage
                | LimitationCode::PayloadIdentityMissing
                | LimitationCode::StaleInput
        )
    });
    if blocked && v.availability != ObservationAvailability::Unavailable {
        return false;
    }
    if v.source.is_none()
        && !(v.availability == ObservationAvailability::Warming
            || (blocked && v.availability == ObservationAvailability::Unavailable))
    {
        return false;
    }
    if v.limitations.contains(LimitationCode::StaleInput)
        && !matches!(
            v.availability,
            ObservationAvailability::Stale | ObservationAvailability::Unavailable
        )
    {
        return false;
    }
    if v.formula_version != LIQUIDATION_FORMULA_VERSION
        || v.window_us == 0
        || v.retained_samples > MAX_LIQUIDATION_SAMPLES
        || !known(v.limitations)
        || !v
            .limitations
            .contains(LimitationCode::PartialProviderCoverage)
        || v.sides[0].side != LiquidationOrderSide::Buy
        || v.sides[1].side != LiquidationOrderSide::Sell
        || v.sides[0].samples.checked_add(v.sides[1].samples) != Some(v.retained_samples)
        || (v.retained_samples > 0 && v.source.is_none())
        || v.source.is_some() != v.last_input_receive_time_us.is_some()
        || v.last_input_receive_time_us
            .is_some_and(|r| r == 0 || r > v.assessed_at_us)
    {
        return false;
    }
    if v.retained_samples == 0 {
        if v.first_receive_time_us.is_some()
            || v.last_receive_time_us.is_some()
            || v.covered_span_us != 0
        {
            return false;
        }
    } else {
        let Some((first, last)) = v.first_receive_time_us.zip(v.last_receive_time_us) else {
            return false;
        };
        if first == 0
            || first > last
            || last > v.assessed_at_us
            || first <= v.assessed_at_us.saturating_sub(v.window_us)
            || v.covered_span_us != last - first
            || v.last_input_receive_time_us.is_none_or(|r| r < last)
        {
            return false;
        }
    }
    match v.availability {
        ObservationAvailability::Authoritative => return false,
        ObservationAvailability::Partial if v.retained_samples == 0 => return false,
        ObservationAvailability::Warming if v.retained_samples != 0 || v.source.is_some() => {
            return false;
        }
        _ => {}
    }
    v.sides.iter().all(|s| {
        known(s.limitations)
            && side_numbers_are_valid(s)
            && v.limitations
                .iter()
                .all(|code| s.limitations.contains(code))
            && s.limitations
                .contains(LimitationCode::PartialProviderCoverage)
            && [s.notional, s.intensity]
                .into_iter()
                .all(|x| x.is_none_or(|x| x.is_finite() && x >= 0.0))
            && (s.samples > 0 || (s.notional.is_none() && s.intensity.is_none()))
            && (s.intensity.is_none() || (s.notional.is_some() && v.covered_span_us > 0))
            && (v.availability == ObservationAvailability::Partial
                || (s.notional.is_none() && s.intensity.is_none()))
    })
}

fn side_numbers_are_valid(s: &LiquidationSideView) -> bool {
    use LimitationCode as L;
    let blocked = s.limitations.iter().any(|code| {
        !matches!(
            code,
            L::PartialProviderCoverage
                | L::PayloadIdentityMissing
                | L::ZeroDenominator
                | L::ArithmeticOverflow
        )
    });
    (!blocked || (s.notional.is_none() && s.intensity.is_none()))
        && (!(s.limitations.contains(L::ZeroDenominator)
            || s.limitations.contains(L::ArithmeticOverflow))
            || s.intensity.is_none())
}

pub(super) fn encode(out: &mut Vec<u8>, v: LiquidationWindowView) -> Result<(), String> {
    if !valid_view(&v) {
        return Err("invalid liquidation view".into());
    }
    out.extend(v.formula_version.to_le_bytes());
    out.push(1);
    text(out, MeasurementUnit::QuoteAmount.code());
    text(out, MeasurementUnit::QuotePerSecond.code());
    u64_out(out, v.window_us);
    u64_out(out, v.assessed_at_us);
    out.push(u8::from(v.source.is_some()));
    if let Some(s) = v.source {
        for c in [
            s.venue.code(),
            s.market_family.code(),
            s.route.code(),
            s.provenance.code(),
        ] {
            out.extend(c.to_le_bytes());
        }
        text(out, s.pair.as_str());
        for n in [
            s.source_generation,
            s.settings_revision,
            s.settings_fingerprint,
        ] {
            u64_out(out, n);
        }
    }
    for t in [
        v.first_receive_time_us,
        v.last_receive_time_us,
        v.last_input_receive_time_us,
    ] {
        opt_u64(out, t);
    }
    u64_out(out, v.covered_span_us);
    out.extend((v.retained_samples as u32).to_le_bytes());
    out.push(v.availability.code());
    limits(out, v.limitations);
    for s in v.sides {
        out.push(s.side.code());
        out.extend((s.samples as u32).to_le_bytes());
        for value in [s.notional, s.intensity] {
            out.push(u8::from(value.is_some()));
            u64_out(out, value.unwrap_or_default().to_bits());
        }
        limits(out, s.limitations);
    }
    Ok(())
}
pub(super) fn decode(c: &mut RecordCursor<'_>) -> Result<LiquidationWindowView, String> {
    let formula_version = c.u16()?;
    if c.u8()? != 1 {
        return Err("unknown liquidation rate basis".into());
    }
    for unit in [
        MeasurementUnit::QuoteAmount,
        MeasurementUnit::QuotePerSecond,
    ] {
        if c.text()? != unit.code() {
            return Err("invalid liquidation unit".into());
        }
    }
    let window_us = c.u64()?;
    let assessed_at_us = c.u64()?;
    let source = if c.boolean()? {
        let venue = VenueId::from_code(c.u16()?).map_err(code)?;
        let market = MarketFamily::from_code(c.u16()?).map_err(code)?;
        let route = SourceRoute::from_code(c.u16()?).map_err(code)?;
        let provenance = IdentityProvenance::from_code(c.u16()?).map_err(code)?;
        let pair = PairIdentity::new(c.text()?).map_err(code)?;
        Some(SourceIdentity::new(
            venue,
            market,
            pair,
            route,
            provenance,
            c.u64()?,
            c.u64()?,
            c.u64()?,
        ))
    } else {
        None
    };
    let first_receive_time_us = read_opt_u64(c)?;
    let last_receive_time_us = read_opt_u64(c)?;
    let last_input_receive_time_us = read_opt_u64(c)?;
    let covered_span_us = c.u64()?;
    let retained_samples = c.u32()? as usize;
    let availability = ObservationAvailability::from_code(c.u8()?).map_err(code)?;
    let limitations = read_limits(c)?;
    let mut sides = [LiquidationSideView {
        side: LiquidationOrderSide::Buy,
        samples: 0,
        notional: None,
        intensity: None,
        limitations: LimitationSet::default(),
    }; 2];
    for side in &mut sides {
        side.side = LiquidationOrderSide::from_code(c.u8()?).map_err(code)?;
        side.samples = c.u32()? as usize;
        side.notional = read_opt_f64(c)?;
        side.intensity = read_opt_f64(c)?;
        side.limitations = read_limits(c)?;
    }
    let v = LiquidationWindowView {
        formula_version,
        rate_basis: LiquidationRateBasis::ReceivedSnapshotSpan,
        window_us,
        assessed_at_us,
        source,
        first_receive_time_us,
        last_receive_time_us,
        last_input_receive_time_us,
        covered_span_us,
        retained_samples,
        sides,
        limitations,
        availability,
    };
    if !valid_view(&v) {
        return Err("invalid liquidation view".into());
    }
    Ok(v)
}
fn limits(out: &mut Vec<u8>, value: LimitationSet) {
    u64_out(out, value.iter().fold(0, |b, c| b | (1 << (c.code() - 1))));
}
fn read_limits(c: &mut RecordCursor<'_>) -> Result<LimitationSet, String> {
    let value = LimitationSet::from_bits(c.u64()?);
    if !known(value) {
        return Err("unknown liquidation limitation bits".into());
    }
    Ok(value)
}
fn opt_u64(out: &mut Vec<u8>, value: Option<u64>) {
    out.push(u8::from(value.is_some()));
    u64_out(out, value.unwrap_or_default());
}
fn read_opt_u64(c: &mut RecordCursor<'_>) -> Result<Option<u64>, String> {
    let present = c.boolean()?;
    let v = c.u64()?;
    if !present && v != 0 {
        return Err("hidden liquidation timestamp".into());
    }
    Ok(present.then_some(v))
}
fn read_opt_f64(c: &mut RecordCursor<'_>) -> Result<Option<f64>, String> {
    let present = c.boolean()?;
    let v = c.f64()?;
    if !present && v.to_bits() != 0 {
        return Err("hidden liquidation value".into());
    }
    Ok(present.then_some(v))
}
fn u64_out(out: &mut Vec<u8>, v: u64) {
    out.extend(v.to_le_bytes());
}
fn text(out: &mut Vec<u8>, value: &str) {
    out.push(value.len() as u8);
    out.extend(value.as_bytes());
}
fn code(error: IdentityError) -> String {
    format!("invalid liquidation identity: {error:?}")
}
