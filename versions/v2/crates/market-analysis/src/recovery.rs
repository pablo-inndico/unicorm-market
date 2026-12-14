use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_runtime_core::{MarketStateSnapshot, SharedSettingsSnapshot};
#[path = "recovery_merge.rs"]
mod merge;

/// One previous immutable book lease and bounded fixed-region episodes.
pub struct BookRecovery {
    settings: SharedSettingsSnapshot,
    previous: Option<(Arc<MarketStateSnapshot>, BookIdentity)>,
    anchor: Option<(i128, BookIdentity)>,
    episodes: Vec<Option<RecoveryEpisode>>,
    gap_count: u64,
    anchor_midpoint: v2_runtime_core::PriceQuotePerBase,
}
impl BookRecovery {
    pub(crate) fn retained_heap_bytes(&self) -> usize {
        self.episodes.capacity() * std::mem::size_of::<Option<RecoveryEpisode>>()
            + self
                .previous
                .as_ref()
                .map_or(0, |(m, id)| market_lease_bytes(m) + identity_heap(id))
            + self.anchor.as_ref().map_or(0, |(_, id)| identity_heap(id))
    }
    pub fn new(settings: SharedSettingsSnapshot) -> Self {
        let count = settings.candidate().book_analysis.band_edges_bps.len() * 2;
        Self {
            settings,
            previous: None,
            anchor: None,
            episodes: vec![None; count],
            gap_count: 0,
            anchor_midpoint: 0.,
        }
    }
    pub fn settings(&self) -> &SharedSettingsSnapshot {
        &self.settings
    }
    /// A failed input breaks all dependent fixed-region episodes. An outer
    /// consumer must call this even when a brief failure precedes the next sample.
    pub fn invalidate(&mut self) {
        self.previous = None;
        self.anchor = None;
        self.episodes.fill(None);
        self.gap_count = 0;
    }
    pub fn update(&mut self, frame: &AdmittedBook<'_>) -> Result<RecoverySnapshot, AnalysisError> {
        if !Arc::ptr_eq(&self.settings, frame.settings()) {
            return Err(AnalysisError::ForeignSettings);
        }
        let id = BookIdentity::from_frame(frame);
        let m = frame.market();
        let now = frame.as_of_us();
        let center = i128::from(m.exact_bids[0].price.0) + i128::from(m.exact_asks[0].price.0);
        let policy = &self.settings.candidate().book_analysis;
        let cadence = policy.sample_cadence_us;
        let window = self.settings.operation_profile().policy.fast_window_us;
        let had_previous = self.previous.is_some();
        let reset = self.previous.as_ref().is_none_or(|(old, old_id)| {
            old_id.route != id.route
                || old_id.source_generation != id.source_generation
                || old.grid != m.grid
                || self.gap_count != m.gap_count
        });
        if let Some((_, old)) = &self.previous {
            if now <= old.assessed_at_us {
                return Err(AnalysisError::OutOfOrder);
            }
            if !reset && id.sequence < old.sequence {
                return Err(AnalysisError::OutOfOrder);
            }
            if !reset && id.sequence == old.sequence {
                return Err(AnalysisError::Duplicate);
            }
            if !reset && now - old.assessed_at_us < cadence {
                return Err(AnalysisError::BeforeCadence);
            }
        }
        if reset {
            self.previous = None;
            self.anchor = Some((center, id.clone()));
            self.anchor_midpoint = frame.midpoint();
            self.episodes.fill(None);
        }
        let near = policy.band_edges_bps[0];
        let reanchor = self.anchor.as_ref().is_some_and(|(c, _)| {
            !merge::supports(m, true, *c, near) || !merge::supports(m, false, *c, near)
        });
        if reanchor {
            self.previous = None;
            self.anchor = Some((center, id.clone()));
            self.anchor_midpoint = frame.midpoint();
            self.episodes.fill(None);
        }
        let (anchor_center, anchor_id) = self.anchor.as_ref().unwrap();
        let edges = &policy.band_edges_bps;
        let n = edges.len();
        let mut sides = Vec::with_capacity(2);
        for bid in [true, false] {
            let deltas = self.previous.as_ref().map(|(old, old_id)| {
                merge::changes(
                    old,
                    m,
                    bid,
                    *anchor_center,
                    edges,
                    now - old_id.assessed_at_us,
                )
            });
            let mut bands = Vec::with_capacity(n);
            let mut lower = 0.;
            for (k, &upper) in edges.iter().enumerate() {
                let slot = if bid { k } else { k + n };
                let mut changes = Reading::Unavailable(if had_previous && (reset || reanchor) {
                    BookReason::UnknownInterval
                } else {
                    BookReason::Warming
                });
                if let Some((_, old_id)) = &self.previous {
                    let elapsed = now - old_id.assessed_at_us;
                    if elapsed > cadence * 2 {
                        self.episodes[slot] = None;
                        changes = Reading::Unavailable(BookReason::UnknownInterval);
                    } else if let Some(delta) = deltas.as_ref().and_then(|v| v[k].as_ref()) {
                        self.episodes[slot] = episode(
                            self.episodes[slot].take(),
                            delta.before,
                            delta.after,
                            now,
                            old_id.assessed_at_us,
                            window,
                            policy,
                        );
                        changes = Reading::Value(delta.change);
                    } else {
                        self.episodes[slot] = None;
                        changes = Reading::Unavailable(BookReason::UnsupportedRegion);
                    }
                }
                bands.push(RecoveryBand {
                    lower_bps: lower,
                    upper_bps: upper,
                    changes,
                    episode: self.episodes[slot].clone(),
                });
                lower = upper;
            }
            sides.push(bands);
        }
        let result = RecoverySnapshot {
            identity: id.clone(),
            anchor: anchor_id.clone(),
            anchor_midpoint: self.anchor_midpoint,
            previous: self.previous.as_ref().map(|(_, id)| id.clone()),
            formula_version: 1,
            bids: sides.remove(0),
            asks: sides.remove(0),
        };
        self.gap_count = m.gap_count;
        self.previous = Some((frame.publication().market.clone(), id));
        Ok(result)
    }
}

fn episode(
    mut e: Option<RecoveryEpisode>,
    before: f64,
    after: f64,
    now: u64,
    previous: u64,
    window: u64,
    p: &v2_runtime_core::BookAnalysisPolicy,
) -> Option<RecoveryEpisode> {
    if e.as_ref()
        .is_none_or(|e| e.state != RecoveryState::Recovering)
        && before > 0.
        && (before - after) / before >= p.depletion_trigger_fraction
    {
        e = Some(RecoveryEpisode {
            before_quote: before,
            drop_quote: after,
            triggered_at_us: now,
            progress: 0.,
            state: RecoveryState::Recovering,
            observed_bracket_us: None,
        });
    }
    if let Some(e) = e.as_mut() {
        if e.state == RecoveryState::Recovering {
            if now - e.triggered_at_us >= window {
                e.state = RecoveryState::Censored;
            } else {
                e.progress = (after - e.drop_quote) / (e.before_quote - e.drop_quote);
                if e.progress >= p.recovery_fraction {
                    e.state = RecoveryState::Recovered;
                    e.observed_bracket_us = Some((previous, now));
                }
            }
        }
    }
    e
}
