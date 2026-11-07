use crate::{
    AssessmentEnvelope, Authority, BoundedQueue, FailureCode, LatencyDistribution, LatencySummary,
    LatencyWindow, NormalizedEvent, QueueOutcome, QueueSnapshot, Stage, StageHealth,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IngressOutcome {
    Published,
    CanonicalOnly,
}

pub trait SnapshotPublisher {
    fn publish(&mut self, envelope: AssessmentEnvelope) -> Result<(), FailureCode>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CoordinatorConfig {
    pub publication_capacity: usize,
}

impl CoordinatorConfig {
    #[must_use]
    pub fn with_queue_capacities(
        publication_capacity: usize,
        persistence_capacity: usize,
        diagnostics_capacity: usize,
        telemetry_window: usize,
    ) -> CoordinatorConfigWithQueues {
        CoordinatorConfigWithQueues {
            publication_capacity,
            persistence_capacity,
            diagnostics_capacity,
            telemetry_window,
            canonical_deadline_us: 250_000,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CoordinatorConfigWithQueues {
    pub publication_capacity: usize,
    pub persistence_capacity: usize,
    pub diagnostics_capacity: usize,
    pub telemetry_window: usize,
    pub canonical_deadline_us: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CoordinatorSnapshot {
    pub canonical_revision: u64,
    pub publication_depth: usize,
    pub publication_drops: u64,
    /// Legacy scalar retained for wire compatibility; use `source_receive_latency`.
    pub ingress_lag_us: u64,
    /// Legacy scalar retained for wire compatibility; use `canonical_processing_latency`.
    pub canonical_lag_us: u64,
    pub last_envelope: AssessmentEnvelope,
    pub publication_queue: QueueSnapshot,
    pub persistence_queue: QueueSnapshot,
    pub diagnostics_queue: QueueSnapshot,
    /// Legacy summary retained for wire compatibility.
    pub ingress_latency: LatencySummary,
    /// Legacy summary retained for wire compatibility.
    pub canonical_latency: LatencySummary,
    pub source_receive_latency: LatencyDistribution,
    pub canonical_processing_latency: LatencyDistribution,
    pub end_to_end_latency: LatencyDistribution,
    pub deadline_misses: u64,
}

pub struct Coordinator {
    canonical_deadline_us: u64,
    snapshot: CoordinatorSnapshot,
    publication: BoundedQueue<AssessmentEnvelope>,
    persistence: BoundedQueue<AssessmentEnvelope>,
    diagnostics: BoundedQueue<AssessmentEnvelope>,
    ingress_latency: LatencyWindow,
    canonical_latency: LatencyWindow,
    end_to_end_latency: LatencyWindow,
}

impl Coordinator {
    #[must_use]
    pub fn new(config: CoordinatorConfig) -> Self {
        Self::with_queues(CoordinatorConfig::with_queue_capacities(
            config.publication_capacity,
            config.publication_capacity,
            config.publication_capacity,
            128,
        ))
    }

    #[must_use]
    pub fn with_queues(config: CoordinatorConfigWithQueues) -> Self {
        let publication = BoundedQueue::new(config.publication_capacity);
        let persistence = BoundedQueue::new(config.persistence_capacity);
        let diagnostics = BoundedQueue::new(config.diagnostics_capacity);
        let ingress_latency = LatencyWindow::new(config.telemetry_window);
        let canonical_latency = LatencyWindow::new(config.telemetry_window);
        let end_to_end_latency = LatencyWindow::new(config.telemetry_window);
        Self {
            canonical_deadline_us: config.canonical_deadline_us,
            snapshot: CoordinatorSnapshot {
                canonical_revision: 0,
                publication_depth: 0,
                publication_drops: 0,
                ingress_lag_us: 0,
                canonical_lag_us: 0,
                last_envelope: AssessmentEnvelope {
                    stage: Stage::Ingress,
                    revision: 0,
                    health: StageHealth {
                        authority: Authority::Unavailable,
                        failure: FailureCode::None,
                        latency_us: 0,
                    },
                },
                publication_queue: publication.snapshot(),
                persistence_queue: persistence.snapshot(),
                diagnostics_queue: diagnostics.snapshot(),
                ingress_latency: LatencySummary {
                    count: 0,
                    p50_us: 0,
                    p95_us: 0,
                    p99_us: 0,
                    max_us: 0,
                },
                canonical_latency: LatencySummary {
                    count: 0,
                    p50_us: 0,
                    p95_us: 0,
                    p99_us: 0,
                    max_us: 0,
                },
                source_receive_latency: ingress_latency.distribution(),
                canonical_processing_latency: canonical_latency.distribution(),
                end_to_end_latency: end_to_end_latency.distribution(),
                deadline_misses: 0,
            },
            publication,
            persistence,
            diagnostics,
            ingress_latency,
            canonical_latency,
            end_to_end_latency,
        }
    }

    pub fn accept(
        &mut self,
        revision: u64,
        received_us: u64,
        canonical_us: u64,
    ) -> Result<IngressOutcome, FailureCode> {
        self.accept_event(&NormalizedEvent::new(
            revision,
            revision,
            received_us,
            canonical_us,
            "legacy-adapter",
        ))
    }

    pub fn accept_event(&mut self, event: &NormalizedEvent) -> Result<IngressOutcome, FailureCode> {
        event.validate()?;
        if event.revision <= self.snapshot.canonical_revision {
            return Err(FailureCode::Stale);
        }
        let canonical_latency = event.canonical_us - event.received_us;
        let source_latency = event
            .source_event_us
            .and_then(|source_us| event.received_us.checked_sub(source_us));
        let end_to_end_latency = match (event.source_event_us, source_latency) {
            (Some(source_us), Some(_)) => Some(event.canonical_us - source_us),
            _ => None,
        };
        self.snapshot.canonical_revision = event.revision;
        self.snapshot.ingress_lag_us = source_latency.unwrap_or(0);
        self.snapshot.canonical_lag_us = canonical_latency;
        let deadline_latency = end_to_end_latency.unwrap_or(canonical_latency);
        if deadline_latency > self.config_deadline_us() {
            self.snapshot.deadline_misses += 1;
        }
        match (event.source_event_us, source_latency) {
            (Some(_), Some(latency)) => self.ingress_latency.observe(latency),
            (Some(_), None) => self.ingress_latency.observe_clock_skew(),
            (None, _) => {}
        }
        match (event.source_event_us, end_to_end_latency) {
            (Some(_), Some(latency)) => self.end_to_end_latency.observe(latency),
            (Some(_), None) => self.end_to_end_latency.observe_clock_skew(),
            (None, _) => {}
        }
        self.canonical_latency.observe(canonical_latency);
        self.snapshot.last_envelope = AssessmentEnvelope {
            stage: Stage::Canonical,
            revision: event.revision,
            health: StageHealth {
                authority: Authority::Available,
                failure: FailureCode::None,
                latency_us: canonical_latency,
            },
        };

        let publication =
            self.publication
                .push_at(self.snapshot.last_envelope, true, event.canonical_us);
        let _ = self
            .persistence
            .push_at(self.snapshot.last_envelope, false, event.canonical_us);
        let _ = self
            .diagnostics
            .push_at(self.snapshot.last_envelope, false, event.canonical_us);
        self.refresh_snapshot();
        Ok(match publication {
            QueueOutcome::Dropped => IngressOutcome::CanonicalOnly,
            QueueOutcome::Enqueued | QueueOutcome::Coalesced => IngressOutcome::Published,
        })
    }

    pub fn accept_with_publisher<P: SnapshotPublisher>(
        &mut self,
        revision: u64,
        received_us: u64,
        canonical_us: u64,
        publisher: &mut P,
    ) -> Result<IngressOutcome, FailureCode> {
        let outcome = self.accept(revision, received_us, canonical_us)?;
        if publisher.publish(self.snapshot.last_envelope).is_err() {
            self.publication.record_drop();
            self.refresh_snapshot();
        }
        Ok(outcome)
    }

    #[must_use]
    pub fn snapshot(&self) -> CoordinatorSnapshot {
        self.snapshot
    }

    fn refresh_snapshot(&mut self) {
        self.snapshot.publication_queue = self.publication.snapshot();
        self.snapshot.persistence_queue = self.persistence.snapshot();
        self.snapshot.diagnostics_queue = self.diagnostics.snapshot();
        self.snapshot.publication_depth = self.snapshot.publication_queue.depth;
        self.snapshot.publication_drops = self.snapshot.publication_queue.drops;
        self.snapshot.ingress_latency = self.ingress_latency.summary();
        self.snapshot.canonical_latency = self.canonical_latency.summary();
        self.snapshot.source_receive_latency = self.ingress_latency.distribution();
        self.snapshot.canonical_processing_latency = self.canonical_latency.distribution();
        self.snapshot.end_to_end_latency = self.end_to_end_latency.distribution();
    }

    fn config_deadline_us(&self) -> u64 {
        self.canonical_deadline_us
    }
}

#[cfg(test)]
#[path = "coordinator_spec.rs"]
mod spec;
