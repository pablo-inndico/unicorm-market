//! Virtual paths of the candidates still waiting for their outcome.
use crate::Algorithm;
use v2_entry_signals::{ContextBucket, Direction, PathOutcome, VirtualPath};
use v2_operation_settings::OperationSnapshot;
use v2_risk_contracts::{PlanFigures, TradeSide};
use v2_runtime_core::UnixMicros;

/// What is needed to follow one candidate to its outcome.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathSpec {
    pub algorithm: Algorithm,
    pub side: TradeSide,
    pub bucket: ContextBucket,
    path: VirtualPath,
    target_net_quote: f64,
    stop_net_quote: f64,
    timeout_cost_quote: f64,
    notional_quote: f64,
}

impl PathSpec {
    pub fn new(
        algorithm: Algorithm,
        bucket: ContextBucket,
        figures: &PlanFigures,
        target_bps: f64,
        stop_bps: f64,
        now_us: UnixMicros,
        settings: &OperationSnapshot,
    ) -> Self {
        let direction = match figures.side {
            TradeSide::Long => Direction::Up,
            TradeSide::Short => Direction::Down,
        };
        let mid = figures.origin_midpoint;
        // Same horizon as the volatility window and the trade deadline.
        let horizon_us = settings.barriers.horizon_secs * 1_000_000;
        let max_gap_us = settings.cadence.path_max_gap_secs * 1_000_000;
        let (target, stop) = (target_bps, stop_bps);
        Self {
            algorithm,
            side: figures.side,
            bucket,
            path: VirtualPath::open(direction, mid, target, stop, now_us, horizon_us, max_gap_us),
            target_net_quote: figures.target.net_quote,
            stop_net_quote: figures.stop.net_quote,
            timeout_cost_quote: figures.timeout.cost_at_reference_quote,
            notional_quote: figures.entry_notional_quote,
        }
    }
}

/// A candidate whose virtual path ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Resolved {
    pub candidate_id: i64,
    pub algorithm: Algorithm,
    pub side: TradeSide,
    pub bucket: ContextBucket,
    pub outcome: PathOutcome,
    /// Signed midpoint return at the resolution, in basis points.
    pub return_bps: f64,
    /// Planned net result of that route; a timeout pays the planned
    /// timeout cost on its realized return. Zero for a censored path.
    pub net_quote: f64,
}

/// The open virtual paths.
#[derive(Clone, Debug, Default)]
pub struct PathBook {
    open: Vec<(i64, PathSpec)>,
}

impl PathBook {
    pub fn add(&mut self, candidate_id: i64, spec: PathSpec) {
        self.open.push((candidate_id, spec));
    }
    pub fn len(&self) -> usize {
        self.open.len()
    }
    pub fn is_empty(&self) -> bool {
        self.open.is_empty()
    }
    /// Offers a midpoint to every open path and returns those that ended.
    pub fn observe(&mut self, now_us: UnixMicros, mid: f64) -> Vec<Resolved> {
        let mut resolved = Vec::new();
        self.open.retain_mut(|(candidate_id, spec)| {
            let Some(outcome) = spec.path.observe(now_us, mid) else {
                return true;
            };
            let return_bps = spec.path.return_bps(mid);
            let net_quote = match outcome {
                PathOutcome::Target => spec.target_net_quote,
                PathOutcome::Stop => spec.stop_net_quote,
                PathOutcome::Timeout { return_bps } => {
                    return_bps / 10_000.0 * spec.notional_quote - spec.timeout_cost_quote
                }
                PathOutcome::Censored => 0.0,
            };
            resolved.push(Resolved {
                candidate_id: *candidate_id,
                algorithm: spec.algorithm,
                side: spec.side,
                bucket: spec.bucket,
                outcome,
                return_bps,
                net_quote,
            });
            false
        });
        resolved
    }
}
