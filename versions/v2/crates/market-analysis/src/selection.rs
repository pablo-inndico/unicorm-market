//! Selection of precomputed readings, never feature recalculation or imputation.
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_runtime_core::BookValidity;
/// Validate current authority and every child lineage before lending the result.
pub fn admit_book_publication(
    s: &BookAnalysisSnapshot,
    c: &BookReadContext,
) -> Result<(), FeatureError> {
    let id = &s.identity;
    if s.schema_version != 1
        || s.profile.schema_version != 1
        || [
            s.profile.formula_version,
            s.imbalance.formula_version,
            s.structure.formula_version,
            s.persistence.formula_version,
            s.recovery.formula_version,
        ]
        .into_iter()
        .any(|v| v != 1)
    {
        return Err(FeatureError::UnsupportedVersion);
    }
    if !Arc::ptr_eq(&id.settings, &c.settings) {
        return Err(FeatureError::ForeignSettings);
    }
    for child in [
        &s.profile.identity,
        &s.imbalance.identity,
        &s.structure.identity,
        &s.persistence.identity,
        &s.recovery.identity,
    ] {
        if !Arc::ptr_eq(&child.settings, &c.settings) {
            return Err(FeatureError::ForeignSettings);
        }
        if child != id {
            return Err(FeatureError::SourceMismatch);
        }
    }
    if !c.settings.candidate().book_analysis.enabled {
        return Err(FeatureError::Unavailable);
    }
    if c.source.validity != BookValidity::Valid
        || id.route != c.route
        || id.instrument != c.settings.pair().as_str()
        || id.source_generation != c.source.source_generation
        || id.sequence > c.source.sequence
        || id.sequence == 0
        || (id.sequence == c.source.sequence && id.checksum != c.source.checksum)
    {
        return Err(FeatureError::SourceMismatch);
    }
    if id.event_at_us > id.assessed_at_us
        || id.received_at_us > id.published_at_us
        || id.published_at_us > id.assessed_at_us
        || id.assessed_at_us > c.as_of_us
        || c.source.received_at_us > c.as_of_us
    {
        return Err(FeatureError::FutureInput);
    }
    let stale = c.settings.candidate().stale_after_us;
    if c.as_of_us - id.received_at_us > stale || c.as_of_us - c.source.received_at_us > stale {
        return Err(FeatureError::Stale);
    }
    let n = c.settings.candidate().book_analysis.band_edges_bps.len();
    if [
        s.profile.bids.len(),
        s.profile.asks.len(),
        s.imbalance.bands.len(),
        s.structure.bids.len(),
        s.structure.asks.len(),
        s.recovery.bids.len(),
        s.recovery.asks.len(),
    ]
    .into_iter()
    .any(|m| m != n)
    {
        return Err(FeatureError::SourceMismatch);
    }
    if !Arc::ptr_eq(&s.recovery.anchor.settings, &c.settings)
        || s.recovery.anchor.instrument != id.instrument
        || s.recovery.anchor.route != id.route
        || s.recovery.anchor.source_generation != id.source_generation
        || s.recovery.anchor.sequence > id.sequence
        || s.recovery.anchor.assessed_at_us > id.assessed_at_us
    {
        return Err(FeatureError::SourceMismatch);
    }
    Ok(())
}
/// At most two fields of ONE preregistered family per prospective extension.
pub fn select_book_features(
    publication: Arc<BookAnalysisSnapshot>,
    r: &BookFeatureRequest,
    c: &BookReadContext,
) -> Result<SelectedBookFeatures, FeatureError> {
    admit_book_publication(&publication, c)?;
    if r.schema_version != 1 || r.formula_version != 1 {
        return Err(FeatureError::UnsupportedVersion);
    }
    if r.horizon_us != c.settings.candidate().operation_horizon_us {
        return Err(FeatureError::WrongHorizon);
    }
    if r.feature_set_version.is_empty()
        || r.feature_set_version.len() > 128
        || r.fields.is_empty()
        || r.fields.len() > 2
        || r.max_age_us == 0
        || r.max_age_us > c.settings.candidate().stale_after_us
    {
        return Err(FeatureError::InvalidRequest);
    }
    if c.as_of_us - publication.identity.received_at_us > r.max_age_us {
        return Err(FeatureError::Stale);
    }
    let mut values = Vec::with_capacity(r.fields.len());
    for (k, field) in r.fields.iter().enumerate() {
        if field.unit != field.kind.unit() {
            return Err(FeatureError::WrongUnit);
        }
        if field.kind.family() != r.family
            || r.fields[..k].iter().any(|f| {
                f.kind == field.kind
                    && f.side == field.side
                    && f.band == field.band
                    && f.price_ticks == field.price_ticks
            })
        {
            return Err(FeatureError::InvalidRequest);
        }
        let selected = select(&publication, *field)?;
        if field.required {
            if let Some(reason) = selected.missing {
                return Err(FeatureError::RequiredMissing(reason));
            }
        }
        values.push(selected);
    }
    Ok(SelectedBookFeatures {
        publication,
        feature_set_version: r.feature_set_version.clone(),
        horizon_us: r.horizon_us,
        values,
    })
}
fn select(s: &BookAnalysisSnapshot, f: BookField) -> Result<SelectedBookValue, FeatureError> {
    if (f.kind == BookFeatureKind::Imbalance) != (f.side == BookFeatureSide::Both) {
        return Err(FeatureError::InvalidRequest);
    }
    let bid = f.side == BookFeatureSide::Bid;
    let bands = if bid {
        &s.profile.bids
    } else {
        &s.profile.asks
    };
    let band = bands.get(f.band).ok_or(FeatureError::InvalidRequest)?;
    let mut region = FeatureRegion::DistanceBand {
        lower_bps: band.lower_bps,
        upper_bps: band.upper_bps,
        midpoint: s.profile.midpoint,
    };
    let mut window = FeatureWindow::Point;
    if f.kind != BookFeatureKind::PersistenceOccupancy && f.price_ticks.is_some() {
        return Err(FeatureError::InvalidRequest);
    }
    let reading = match f.kind {
        BookFeatureKind::DepthQuote => band.depth,
        BookFeatureKind::Imbalance => s.imbalance.bands[f.band],
        BookFeatureKind::ConcentrationShare => match band.structure.largest_level {
            Reading::Value(v) => Reading::Value(v.share),
            Reading::Unavailable(r) => Reading::Unavailable(r),
        },
        BookFeatureKind::GapBps => match band.structure.interior_gap {
            Reading::Value(v) => Reading::Value(v.spacing_bps),
            Reading::Unavailable(r) => Reading::Unavailable(r),
        },
        BookFeatureKind::PersistenceOccupancy => {
            let price = f.price_ticks.ok_or(FeatureError::InvalidRequest)?;
            region = FeatureRegion::AbsolutePrice {
                side: f.side,
                price_ticks: price,
            };
            let anchor = s
                .persistence
                .anchors
                .iter()
                .find(|a| (a.side == BookSide::Bid) == bid && a.price_ticks == price);
            window = FeatureWindow::Fast {
                window_us: s
                    .identity
                    .settings
                    .operation_profile()
                    .policy
                    .fast_window_us,
                coverage_bps: anchor.map_or(0, |a| a.temporal_coverage_bps),
            };
            match anchor {
                Some(a) if a.ready => a.occupancy_proxy,
                Some(_) => Reading::Unavailable(BookReason::Warming),
                None => Reading::Unavailable(BookReason::TrackingCapacity),
            }
        }
        BookFeatureKind::RecoveryProgress => {
            let b = &if bid {
                &s.recovery.bids
            } else {
                &s.recovery.asks
            }[f.band];
            region = FeatureRegion::FixedBand {
                lower_bps: b.lower_bps,
                upper_bps: b.upper_bps,
                midpoint: s.recovery.anchor_midpoint,
                anchor_sequence: s.recovery.anchor.sequence,
            };
            window = FeatureWindow::Episode {
                triggered_at_us: b.episode.as_ref().map(|e| e.triggered_at_us),
            };
            match &b.episode {
                Some(e) if e.state == RecoveryState::Censored => {
                    Reading::Unavailable(BookReason::Censored)
                }
                Some(e) => Reading::Value(e.progress),
                None => match b.changes {
                    Reading::Unavailable(r) => Reading::Unavailable(r),
                    _ => Reading::Unavailable(BookReason::NoEpisode),
                },
            }
        }
    };
    let (value, missing) = match reading {
        Reading::Value(v) if v.is_finite() => (Some(v), None),
        Reading::Value(_) => return Err(FeatureError::Unavailable),
        Reading::Unavailable(r) => (None, Some(r)),
    };
    Ok(SelectedBookValue {
        field: f,
        value,
        missing,
        unit: f.unit,
        region,
        window,
    })
}
