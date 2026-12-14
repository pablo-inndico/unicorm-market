//! Projection only: no book feature or percentile recalculation.
use v2_analysis_contracts::{operator_book::*, *};
pub fn fill(v: &mut BookView, s: &BookAnalysisSnapshot) {
    v.route = s.identity.route.clone();
    v.pair = s.identity.instrument.clone();
    v.source_generation = s.identity.source_generation;
    v.sequence = s.identity.sequence;
    v.provenance = Some(BookProvenance {
        publication_revision: s.identity.publication_revision,
        event_at_us: s.identity.event_at_us,
        received_at_us: s.identity.received_at_us,
        published_at_us: s.identity.published_at_us,
        calculated_at_us: s.identity.assessed_at_us,
        midpoint: s.profile.midpoint,
        recovery_anchor_midpoint: s.recovery.anchor_midpoint,
        recovery_anchor_sequence: s.recovery.anchor.sequence,
        fast_window_us: s
            .identity
            .settings
            .operation_profile()
            .policy
            .fast_window_us,
    });
    v.age_us = v.assessed_at_us.checked_sub(s.identity.received_at_us);
    for (k, (bid, ask)) in s.profile.bids.iter().zip(&s.profile.asks).enumerate() {
        let bs = s.structure.bids[k];
        let a = s.structure.asks[k];
        let br = &s.recovery.bids[k];
        let ar = &s.recovery.asks[k];
        v.bands.push(BookBandRow {
            lower_bps: bid.lower_bps,
            upper_bps: bid.upper_bps,
            bid_quote: bid.depth.value(),
            ask_quote: ask.depth.value(),
            bid_cumulative_quote: bid.cumulative_depth.value(),
            ask_cumulative_quote: ask.cumulative_depth.value(),
            imbalance: s.imbalance.bands[k].value(),
            bid_top_price: bs.largest_level.value().map(|x| x.price),
            ask_top_price: a.largest_level.value().map(|x| x.price),
            bid_top_share: bs.largest_level.value().map(|x| x.share),
            ask_top_share: a.largest_level.value().map(|x| x.share),
            bid_gap_bps: bs.interior_gap.value().map(|x| x.spacing_bps),
            ask_gap_bps: a.interior_gap.value().map(|x| x.spacing_bps),
            bid_recovery: br.episode.as_ref().map(|x| x.progress),
            ask_recovery: ar.episode.as_ref().map(|x| x.progress),
            bid_addition_quote: br.changes.value().map(|x| x.addition_quote),
            ask_addition_quote: ar.changes.value().map(|x| x.addition_quote),
            bid_reduction_quote: br.changes.value().map(|x| x.reduction_quote),
            ask_reduction_quote: ar.changes.value().map(|x| x.reduction_quote),
            bid_recovery_state: br
                .episode
                .as_ref()
                .map_or_else(|| change_state(br.changes), |x| format!("{:?}", x.state)),
            ask_recovery_state: ar
                .episode
                .as_ref()
                .map_or_else(|| change_state(ar.changes), |x| format!("{:?}", x.state)),
            bid_structure_reason: format!(
                "top {}; gap {}",
                reason(bs.largest_level),
                reason(bs.interior_gap)
            ),
            ask_structure_reason: format!(
                "top {}; gap {}",
                reason(a.largest_level),
                reason(a.interior_gap)
            ),
            bid_reason: reason(bid.depth),
            ask_reason: reason(ask.depth),
        });
    }
    v.anchors = s
        .persistence
        .anchors
        .iter()
        .map(|a| BookAnchorRow {
            side: format!("{:?}", a.side),
            price: a.price,
            occupancy: a.occupancy_proxy.value(),
            coverage_bps: a.temporal_coverage_bps,
            run_us: a.current_sampled_run_us,
            ready: a.ready,
            reason: if a.ready {
                reason(a.occupancy_proxy)
            } else {
                match a.occupancy_proxy {
                    Reading::Unavailable(r) => format!("{r:?}"),
                    _ => "Warming".into(),
                }
            },
        })
        .collect();
    if s.persistence.capacity_limited {
        v.reason.push_str("; persistence tracking capacity limited");
    }
}
fn reason<T>(v: Reading<T>) -> String {
    match v {
        Reading::Value(_) => "READY".into(),
        Reading::Unavailable(r) => format!("{r:?}"),
    }
}

fn change_state(v: Reading<ObservedChanges>) -> String {
    match v {
        Reading::Value(_) => "NO_EPISODE".into(),
        Reading::Unavailable(r) => format!("{r:?}"),
    }
}

use super::lane::LaneCache;
use std::sync::Arc;
impl AnalysisPublicationPort for LaneCache {
    fn book(&self, c: &BookReadContext) -> Result<Arc<BookAnalysisSnapshot>, FeatureError> {
        if self.status != "ADVISORY" {
            return Err(FeatureError::Unavailable);
        }
        let snapshot = self.snapshot.as_ref().ok_or(FeatureError::Unavailable)?;
        v2_market_analysis::admit_book_publication(snapshot, c)?;
        Ok(snapshot.clone())
    }
}
