//! Bounded native witnesses; an origin receipt can audit its six accepted scopes.
use super::*;
pub(super) fn proof(p: &SampledContextProof) -> serde_json::Value {
    let window = |w: &SampledWindowProof| {
        json!({"window_us":w.window_us,"first_index":w.first_index,
        "last_index":w.last_index,"observations":w.observations,"predecessor_index":w.predecessor_index,
        "predecessor_known":w.predecessor_known,"contributions_observed":w.contributions_observed})
    };
    json!({"series_epoch":p.series_epoch,"raw_transitions":p.raw_transitions,"raw_gaps":p.raw_gaps,
        "unknown_transitions":p.unknown_transitions,"missing_publications":p.missing_publications,
        "cadence_us":p.context.cadence_us,"fast":window(&p.fast),"slow":window(&p.slow)})
}
fn stamp(p: &SourceStamp) -> serde_json::Value {
    json!({"owner":format!("{:?}",p.current.owner),"instrument":p.current.instrument,"route":p.current.route,
        "generation":p.current.generation,"sequence":p.current.sequence,"valid":p.current.valid,
        "event_at_us":p.event_at_us,"received_at_us":p.received_at_us,"calculated_at_us":p.calculated_at_us,
        "published_at_us":p.published_at_us,"publication_revision":p.publication_revision,"window_generation":p.window_generation})
}
pub(super) fn selection(s: &SelectedAnalysisFeatures) -> serde_json::Value {
    let scopes:Vec<_>=s.metrics.iter().map(|m|json!({"reason":format!("{:?}",m.reason),
        "source":m.source.as_deref().map(stamp),"scope":m.scope.map(|q|json!({"window_us":q.window_us,
        "quality_window_us":q.quality_window_us,"previous_sequence":q.previous_sequence,
        "temporal_coverage_bps":q.temporal_coverage_bps,"sample_coverage_bps":q.sample_coverage_bps,
        "region":q.region.map(|r|json!([r.bid_levels,r.ask_levels,r.farthest_bid,r.farthest_ask]))}))})).collect();
    let pair=s.input.evidence.as_ref().and_then(|e|e.liquidity.as_ref()).map(|l|json!({
        "window_us":l.window_us,"current":stamp(&l.current),"previous":l.previous.as_deref().map(stamp)}));
    json!({"metrics":scopes,"pair":pair})
}
