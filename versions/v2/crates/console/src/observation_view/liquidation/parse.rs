use super::LiquidationView;
use v2_market_observation::{
    IdentityProvenance, LimitationSet, MarketFamily, ObservationAvailability, PairIdentity,
    ProviderSampleIdentity, SourceIdentity, SourceRoute, VenueId,
    liquidation::{
        LiquidationDetails, LiquidationInstrument, LiquidationObservationSnapshot,
        LiquidationOrderSide, LiquidationOrderStatus, LiquidationQuantityUnit,
        LiquidationRateBasis, LiquidationSideView, LiquidationSnapshotFact, LiquidationWindowView,
    },
};
use v2_runtime_core::MeasurementUnit;

pub(super) fn parse(
    section: &str,
    revision: u64,
    fingerprint: u64,
    published_at_us: u64,
) -> Result<LiquidationView, String> {
    let f = section.split(',').collect::<Vec<_>>();
    if f.len() != 56
        || f[0] != "liq1"
        || f[1] != "1"
        || f[7] != "received_snapshot_span"
        || f[8] != MeasurementUnit::QuoteAmount.code()
        || f[9] != MeasurementUnit::QuotePerSecond.code()
    {
        return Err("unsupported liquidation section shape, formula basis or units".to_owned());
    }
    if n::<u64>(&f, 2)? != revision
        || n::<u64>(&f, 3)? != fingerprint
        || n::<u64>(&f, 4)? != published_at_us
    {
        return Err("liquidation parent identity mismatch".to_owned());
    }
    let source = if present(&f, 19)? {
        Some(SourceIdentity::new(
            VenueId::from_code(n(&f, 20)?).map_err(|_| "unknown liquidation venue")?,
            MarketFamily::from_code(n(&f, 21)?).map_err(|_| "unknown liquidation market")?,
            PairIdentity::new(f[22]).map_err(|_| "invalid liquidation pair")?,
            SourceRoute::from_code(n(&f, 23)?).map_err(|_| "unknown liquidation route")?,
            IdentityProvenance::from_code(n(&f, 24)?)
                .map_err(|_| "unknown liquidation provenance")?,
            n(&f, 25)?,
            n(&f, 26)?,
            n(&f, 27)?,
        ))
    } else {
        inactive(&f, 20..28, 22)?;
        None
    };
    let side = |start| -> Result<LiquidationSideView, String> {
        Ok(LiquidationSideView {
            side: LiquidationOrderSide::from_code(n(&f, start)?)
                .map_err(|_| "unknown liquidation order side")?,
            samples: n(&f, start + 1)?,
            notional: optional(&f, start + 2)?.map(f64::from_bits),
            intensity: optional(&f, start + 3)?.map(f64::from_bits),
            limitations: LimitationSet::from_bits(n(&f, start + 4)?),
        })
    };
    let window = LiquidationWindowView {
        formula_version: n(&f, 6)?,
        rate_basis: LiquidationRateBasis::ReceivedSnapshotSpan,
        window_us: n(&f, 10)?,
        assessed_at_us: n(&f, 11)?,
        first_receive_time_us: optional(&f, 12)?,
        last_receive_time_us: optional(&f, 13)?,
        last_input_receive_time_us: optional(&f, 14)?,
        covered_span_us: n(&f, 15)?,
        retained_samples: n(&f, 16)?,
        availability: ObservationAvailability::from_code(n(&f, 17)?)
            .map_err(|_| "unknown liquidation availability")?,
        limitations: LimitationSet::from_bits(n(&f, 18)?),
        source,
        sides: [side(28)?, side(33)?],
    };
    let latest = if present(&f, 38)? {
        let source = source.ok_or("enriched liquidation input has no source")?;
        Some(LiquidationSnapshotFact {
            sample: ProviderSampleIdentity::new(source, n(&f, 40)?, n(&f, 41)?, n(&f, 42)?)
                .map_err(|_| "invalid enriched liquidation identity")?,
            limitations: LimitationSet::from_bits(n(&f, 39)?),
            details: LiquidationDetails {
                instrument: LiquidationInstrument::new(f[43])
                    .map_err(|_| "invalid liquidation instrument")?,
                side: LiquidationOrderSide::from_code(n(&f, 44)?)
                    .map_err(|_| "unknown last order side")?,
                status: LiquidationOrderStatus::from_code(n(&f, 45)?)
                    .map_err(|_| "unknown liquidation status")?,
                quantity_unit: LiquidationQuantityUnit::from_code(n(&f, 46)?)
                    .map_err(|_| "unknown liquidation quantity unit")?,
                order_price: f64::from_bits(n(&f, 47)?),
                average_price: f64::from_bits(n(&f, 48)?),
                original_quantity: f64::from_bits(n(&f, 49)?),
                last_filled_quantity: f64::from_bits(n(&f, 50)?),
                filled_quantity: f64::from_bits(n(&f, 51)?),
                trade_time_us: n(&f, 52)?,
            },
        })
    } else {
        inactive(&f, 39..53, 43)?;
        None
    };
    let snapshot = LiquidationObservationSnapshot {
        schema_version: 1,
        settings_revision: revision,
        settings_fingerprint: fingerprint,
        owner_generation: n(&f, 5)?,
        latest,
        window,
    };
    if !snapshot.is_valid() {
        return Err("invalid liquidation state or side authority".to_owned());
    }
    let view = LiquidationView {
        snapshot,
        published_at_us,
        latest_age_us: optional(&f, 53)?,
        input_age_us: optional(&f, 54)?,
        assessment_age_us: optional(&f, 55)?,
    };
    for (time, age) in [
        (
            latest.map(|last| last.sample.receive_time_us),
            view.latest_age_us,
        ),
        (window.last_input_receive_time_us, view.input_age_us),
        (
            (window.assessed_at_us != 0).then_some(window.assessed_at_us),
            view.assessment_age_us,
        ),
    ] {
        if time.and_then(|time| published_at_us.checked_sub(time)) != age {
            return Err("liquidation age does not match publication clock".to_owned());
        }
    }
    Ok(view)
}

fn n<T: std::str::FromStr>(fields: &[&str], index: usize) -> Result<T, String> {
    fields[index]
        .parse()
        .map_err(|_| "invalid liquidation number".to_owned())
}
fn optional(fields: &[&str], index: usize) -> Result<Option<u64>, String> {
    if fields[index] == "-" {
        Ok(None)
    } else {
        n(fields, index).map(Some)
    }
}
fn present(fields: &[&str], index: usize) -> Result<bool, String> {
    match fields[index] {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err("invalid liquidation presence".to_owned()),
    }
}
fn inactive(fields: &[&str], range: std::ops::Range<usize>, text: usize) -> Result<(), String> {
    if range
        .into_iter()
        .all(|i| fields[i] == if i == text { "-" } else { "0" })
    {
        Ok(())
    } else {
        Err("hidden inactive liquidation fields".to_owned())
    }
}
