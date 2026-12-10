//! Pure admission over existing native publications. No aggregation or transport.
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_runtime_core::{INTERNAL_MEASUREMENT_SCHEMA_VERSION, SharedSettingsSnapshot};
mod context;
mod evidence;
const CAP: usize = 8 * 1024 * 1024;
const RESERVE: usize = 32768;
/// Independent six-slot read report; a missing family never erases another family.
pub fn admit_analysis_inputs(
    input: Arc<AnalysisInputView>,
    c: &AnalysisReadContext,
) -> Result<Arc<SelectedAnalysisFeatures>, InputReason> {
    if input.schema_version != 1
        || input.measurement_schema_version != INTERNAL_MEASUREMENT_SCHEMA_VERSION
    {
        return Err(InputReason::UnsupportedSchema);
    }
    if !Arc::ptr_eq(&input.settings, &c.settings) {
        return Err(InputReason::ForeignSettings);
    }
    if input.assessed_at_us > c.as_of_us {
        return Err(InputReason::FutureInput);
    }
    if c.sources.len() > 3
        || c.sources
            .iter()
            .enumerate()
            .any(|(k, s)| c.sources[..k].iter().any(|p| p.owner == s.owner))
    {
        return Err(InputReason::WrongSource);
    }
    let mut bytes = input
        .requested_owned_bytes()
        .ok_or(InputReason::Capacity)?
        .saturating_add(RESERVE)
        .saturating_add(c.sources.capacity() * std::mem::size_of::<SourceWatermark>());
    for s in &c.sources {
        bytes = bytes
            .saturating_add(s.route.capacity())
            .saturating_add(s.instrument.capacity());
    }
    if bytes > CAP.min(c.available_bytes) {
        return Err(InputReason::Capacity);
    }
    let mut metrics = std::array::from_fn(|k| SelectedNativeMetric {
        contract: BASELINE_METRICS[k].contract(),
        value: None,
        reason: InputReason::MissingInput,
        source: None,
        scope: None,
    });
    for (k, id) in BASELINE_METRICS.into_iter().enumerate() {
        let r = if k < 4 {
            context::read(&input, c, id)
        } else {
            evidence::read(&input, c, id)
        };
        match r {
            Ok(v) => metrics[k] = v,
            Err(reason) => metrics[k].reason = reason,
        }
    }
    let (midpoint, reference_reason) = context::reference(&input, c);
    Ok(Arc::new(SelectedAnalysisFeatures {
        input,
        metrics,
        midpoint,
        reference_reason,
        assessed_at_us: c.as_of_us,
        requested_bytes: bytes,
    }))
}
fn same(s: &SharedSettingsSnapshot, input: &AnalysisInputView) -> Result<(), InputReason> {
    if Arc::ptr_eq(s, &input.settings) {
        Ok(())
    } else {
        Err(InputReason::ForeignSettings)
    }
}
pub(crate) fn source(
    s: &SourceStamp,
    input: &AnalysisInputView,
    c: &AnalysisReadContext,
    owner: InputOwner,
    budget: u64,
) -> Result<(), InputReason> {
    let expected = c
        .sources
        .iter()
        .find(|x| x.owner == owner)
        .ok_or(InputReason::MissingProvenance)?;
    if s.current.owner != owner
        || s.current.instrument != input.settings.pair().as_str()
        || expected.instrument != s.current.instrument
        || s.current.route.is_empty()
        || s.current.route.len() > 256
        || s.current.route != expected.route
        || !s.current.valid
        || !expected.valid
    {
        return Err(InputReason::WrongSource);
    }
    if s.current.generation == 0 || s.current.generation != expected.generation {
        return Err(InputReason::GenerationChanged);
    }
    if s.current.sequence == 0 || s.publication_revision == 0 {
        return Err(InputReason::MissingProvenance);
    }
    if s.current.sequence > expected.sequence {
        return Err(InputReason::OutOfOrder);
    }
    if s.event_at_us > s.calculated_at_us
        || s.received_at_us > s.calculated_at_us
        || s.calculated_at_us > s.published_at_us
        || s.published_at_us > input.assessed_at_us
    {
        return Err(InputReason::FutureInput);
    }
    if c.as_of_us - s.received_at_us > budget {
        return Err(InputReason::Stale);
    }
    Ok(())
}
fn epoch(s: &SourceStamp) -> Result<(), InputReason> {
    match s.window_generation {
        None => Err(InputReason::MissingProvenance),
        Some(g) if g != s.current.generation => Err(InputReason::GenerationChanged),
        _ => Ok(()),
    }
}
fn region(r: Option<BookRegion>, midpoint: Option<f64>) -> Result<BookRegion, InputReason> {
    let r = r.ok_or(InputReason::MissingProvenance)?;
    if r.bid_levels == 0
        || r.ask_levels == 0
        || r.bid_levels.max(r.ask_levels) > v2_runtime_core::CANONICAL_BOOK_LEVELS
        || !r.farthest_bid.is_finite()
        || !r.farthest_ask.is_finite()
        || r.farthest_bid <= 0.
        || r.farthest_bid >= r.farthest_ask
        || midpoint.is_some_and(|m| m <= r.farthest_bid || m >= r.farthest_ask)
    {
        return Err(InputReason::WrongScope);
    }
    Ok(r)
}
fn value(v: Option<f64>, id: BaselineMetric) -> Result<f64, InputReason> {
    let v = v.ok_or(InputReason::MissingInput)?;
    if !v.is_finite() {
        return Err(InputReason::NonFinite);
    }
    let valid = match id {
        BaselineMetric::Spread
        | BaselineMetric::FastVolatility
        | BaselineMetric::SlowVolatility => v >= 0.,
        BaselineMetric::DepthImbalance | BaselineMetric::ExecutedImbalance => {
            (-1.0..=1.0).contains(&v)
        }
        _ => true,
    };
    if valid {
        Ok(v)
    } else {
        Err(InputReason::OutOfRange)
    }
}
