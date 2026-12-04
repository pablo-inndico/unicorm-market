//! Qualify the original published midpoint. Never recompute prices or features.
use super::*;
pub(super) fn validate(
    input: &AnalysisInputView,
    c: &AnalysisReadContext,
    expiry: UnixMicros,
) -> Result<(), InputReason> {
    if c.sources.len() > 3
        || c.sources
            .iter()
            .enumerate()
            .any(|(k, s)| c.sources[..k].iter().any(|p| p.owner == s.owner))
    {
        return Err(InputReason::WrongSource);
    }
    let p = input.context.as_ref().ok_or(InputReason::MissingInput)?;
    if !Arc::ptr_eq(&p.settings, &c.settings) {
        return Err(InputReason::ForeignSettings);
    }
    let n = &p.snapshot;
    let s = p.source.as_ref().ok_or(InputReason::MissingProvenance)?;
    let actual = c
        .sources
        .iter()
        .find(|x| x.owner == InputOwner::Context)
        .ok_or(InputReason::MissingProvenance)?;
    if s.current.owner != InputOwner::Context
        || !s.current.valid
        || !actual.valid
        || s.current.instrument != c.settings.pair().as_str()
        || actual.instrument != s.current.instrument
        || s.current.route.is_empty()
        || s.current.route.len() > 256
        || actual.route != s.current.route
    {
        return Err(InputReason::WrongSource);
    }
    if s.current.generation == 0 || s.current.generation != actual.generation {
        return Err(InputReason::GenerationChanged);
    }
    if s.current.sequence == 0 || s.publication_revision == 0 {
        return Err(InputReason::MissingProvenance);
    }
    if s.current.sequence != actual.sequence {
        return Err(InputReason::OutOfOrder);
    }
    if s.event_at_us > s.calculated_at_us
        || s.received_at_us > s.calculated_at_us
        || s.calculated_at_us > s.published_at_us
        || s.published_at_us > input.assessed_at_us
    {
        return Err(InputReason::FutureInput);
    }
    let limit = s
        .received_at_us
        .checked_add(c.settings.candidate().stale_after_us)
        .ok_or(InputReason::OutOfRange)?;
    if c.as_of_us > limit || expiry > limit {
        return Err(InputReason::Stale);
    }
    if n.source_revision != c.settings.revision()
        || n.source_fingerprint != c.settings.fingerprint()
    {
        return Err(InputReason::ForeignSettings);
    }
    if n.policy != c.settings.operation_profile().policy
        || n.cadence_us != n.policy.decision_cadence_us
    {
        return Err(InputReason::WrongScope);
    }
    if n.last_sample_index.is_none()
        || n.last_tick_us > s.calculated_at_us
        || s.calculated_at_us - n.last_tick_us >= n.cadence_us
        || s.calculated_at_us - s.received_at_us != n.latest_source_age_us
    {
        return Err(InputReason::MissingProvenance);
    }
    if !n.fast.valid_book {
        return Err(InputReason::InvalidBook);
    }
    let mid = n.fast.mid_price.ok_or(InputReason::MissingInput)?;
    if !mid.is_finite() || mid <= 0. {
        return Err(InputReason::InvalidBook);
    }
    let r = p.region.ok_or(InputReason::MissingProvenance)?;
    if r.bid_levels == 0
        || r.ask_levels == 0
        || r.bid_levels > 1000
        || r.ask_levels > 1000
        || !r.farthest_bid.is_finite()
        || !r.farthest_ask.is_finite()
        || r.farthest_bid <= 0.
        || r.farthest_bid >= mid
        || r.farthest_ask <= mid
    {
        return Err(InputReason::WrongScope);
    }
    Ok(())
}
