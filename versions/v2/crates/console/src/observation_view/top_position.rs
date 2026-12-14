//! Passive F3 tp1 presentation: provider facts, supplied metrics and access origin.
use ratatui::{
    style::{Color, Style},
    text::{Line, Span},
};
use v2_market_observation::{
    DataClass, IdentityProvenance, LimitationSet, MarketFamily, ObservationAvailability as A,
    ObservationFamily, PairIdentity, SourceRoute, VenueId,
    positioning::top_position::quality::TopTraderPositionQualityKind as K,
};
#[derive(Clone, Debug, PartialEq)]
pub(super) struct TopPositionView {
    revision: u64,
    fingerprint: u64,
    pair: String,
    generation: u64,
    availability: A,
    values: Option<[f64; 3]>,
    change: Option<f64>,
    change_availability: A,
    provider_age: Option<u64>,
    receipt_age: Option<u64>,
    period: u64,
    periods: u64,
    quality: Option<K>,
    blocked: bool,
    origin: Option<(u64, u64, u64, u64)>,
}
pub(super) fn parse(
    section: &str,
    revision: u64,
    fingerprint: u64,
    published: u64,
) -> Result<TopPositionView, String> {
    if section.len() > 4096 {
        return Err("oversized F3 section".into());
    }
    let f = section.split(',').collect::<Vec<_>>();
    if f.len() != 56
        || f[0] != "tp1"
        || f[1] != "1"
        || n(&f, 2)? != revision
        || n(&f, 3)? != fingerprint
        || n(&f, 4)? == 0
        || n(&f, 4)? > published
    {
        return Err("invalid F3 scope/version/clock".into());
    }
    let availability = decode_availability(n(&f, 6)?)?;
    let _ = limits(n(&f, 7)?)?;
    let generation = n(&f, 5)?;
    if f[8] != "-" {
        PairIdentity::new(f[8]).map_err(|_| "invalid F3 pair")?;
    }
    let values = if flag(&f, 9)? {
        let v = [
            f64::from_bits(n(&f, 10)?),
            f64::from_bits(n(&f, 11)?),
            f64::from_bits(n(&f, 12)?),
        ];
        if !v[0].is_finite()
            || v[0] < 0.0
            || !v[1..]
                .iter()
                .all(|x| x.is_finite() && (0.0..=1.0).contains(x))
            || n(&f, 13)? != 300_000_000
            || n(&f, 14)? == 0
            || n(&f, 15)? == 0
            || n(&f, 15)? > n(&f, 16)?
            || n(&f, 16)? > n(&f, 4)?
            || n(&f, 17)? == 0
            || generation == 0
        {
            return Err("invalid F3 provider fields".into());
        }
        Some(v)
    } else {
        if f[10..18].iter().any(|x| *x != "0") || availability == A::Authoritative {
            return Err("hidden F3 provider values".into());
        }
        None
    };
    let change_availability = decode_availability(n(&f, 25)?)?;
    let _ = limits(n(&f, 32)?)?;
    if n(&f, 28)? != 8 || n(&f, 29)? != 6 || f[30] != "ratio" || n(&f, 31)? != 300_000_000 {
        return Err("invalid F3 metric identity".into());
    }
    let change = if flag(&f, 26)? {
        let value = f64::from_bits(n(&f, 27)?);
        if !value.is_finite()
            || value < -1.0
            || change_availability != A::Authoritative
            || availability != A::Authoritative
        {
            return Err("invalid F3 metric authority".into());
        }
        Some(value)
    } else {
        if n(&f, 27)? != 0 || change_availability == A::Authoritative {
            return Err("hidden F3 change".into());
        }
        None
    };
    let provider_age = optional(&f, 18)?;
    let receipt_age = optional(&f, 19)?;
    let _ = optional(&f, 20)?;
    let quality = match n(&f, 21)? {
        0 => None,
        x => Some(
            K::from_code(u8::try_from(x).map_err(|_| "invalid F3 quality")?)
                .map_err(|_| "unknown F3 quality")?,
        ),
    };
    let blocked = flag(&f, 36)?;
    let ingress_authoritative = flag(&f, 35)?;
    let ingress_generation = n(&f, 34)?;
    if (!ingress_authoritative || ingress_generation > generation)
        && (availability == A::Authoritative
            || change_availability == A::Authoritative
            || change.is_some())
    {
        return Err("F3 authority contradicts observed ingress".into());
    }
    if blocked && (availability == A::Authoritative || change.is_some()) {
        return Err("blocked F3 access with authority".into());
    }
    let origin = if flag(&f, 37)? {
        if !blocked
            || n(&f, 38)? != u64::from(K::AccessRejected.code())
            || n(&f, 39)? == 0
            || n(&f, 40)? == 0
            || n(&f, 40)? > published
            || n(&f, 41)? == 0
            || n(&f, 42)? != u64::from(DataClass::QualityMetadata.code())
            || n(&f, 43)? != u64::from(ObservationFamily::TopTraderPositionRatio.code())
            || n(&f, 44)? != 0
            || n(&f, 45)? != n(&f, 40)?
            || n(&f, 46)? != n(&f, 40)?
            || n(&f, 48)? != u64::from(VenueId::Binance.code())
            || n(&f, 49)? != u64::from(MarketFamily::UsdM.code())
            || n(&f, 51)? != u64::from(SourceRoute::TopTraderPositionRatio.code())
            || n(&f, 52)? != u64::from(IdentityProvenance::RouteConfigured.code())
            || n(&f, 53)? == 0
            || n(&f, 54)? == 0
        {
            return Err("invalid original F3 access receipt".into());
        }
        PairIdentity::new(f[50]).map_err(|_| "invalid original F3 pair")?;
        let origin_limits = limits(n(&f, 47)?)?;
        if origin_limits
            != LimitationSet::from_codes([
                v2_market_observation::LimitationCode::CredentialUnavailable,
                v2_market_observation::LimitationCode::SourceUnavailable,
            ])
        {
            return Err("invalid original F3 limitations".into());
        }
        Some((n(&f, 54)?, n(&f, 55)?, n(&f, 41)?, n(&f, 53)?))
    } else {
        if f[38..]
            .iter()
            .enumerate()
            .any(|(i, x)| *x != if i == 12 { "-" } else { "0" })
        {
            return Err("hidden original F3 receipt".into());
        }
        None
    };
    Ok(TopPositionView {
        revision,
        fingerprint,
        pair: f[8].into(),
        generation,
        availability,
        values,
        change,
        change_availability,
        provider_age,
        receipt_age,
        period: n(&f, 13)?,
        periods: n(&f, 23)?,
        quality,
        blocked,
        origin,
    })
}
fn n(f: &[&str], i: usize) -> Result<u64, String> {
    f[i].parse().map_err(|_| "invalid F3 number".into())
}
fn flag(f: &[&str], i: usize) -> Result<bool, String> {
    match f[i] {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err("invalid F3 presence".into()),
    }
}
fn optional(f: &[&str], i: usize) -> Result<Option<u64>, String> {
    if f[i] == "-" {
        Ok(None)
    } else {
        n(f, i).map(Some)
    }
}
fn limits(bits: u64) -> Result<LimitationSet, String> {
    let l = LimitationSet::from_bits(bits);
    if l.len() != l.iter().count() {
        Err("unknown F3 limitation".into())
    } else {
        Ok(l)
    }
}
fn decode_availability(n: u64) -> Result<A, String> {
    A::from_code(u8::try_from(n).map_err(|_| "invalid F3 availability")?)
        .map_err(|_| "unknown F3 availability".into())
}
mod rows;
pub(super) use rows::lines;
#[cfg(test)]
#[path = "top_position_spec.rs"]
mod spec;
