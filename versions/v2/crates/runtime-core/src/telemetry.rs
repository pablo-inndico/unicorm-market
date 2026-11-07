use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LatencySummary {
    pub count: usize,
    pub p50_us: u64,
    pub p95_us: u64,
    pub p99_us: u64,
    pub max_us: u64,
}

/// Readiness of a bounded latency distribution.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum LatencyReadiness {
    /// No valid observation has been recorded.
    #[default]
    NoSamples,
    /// Valid observations exist, but not enough for a stable distribution.
    Warming,
    /// The configured minimum sample count has been reached.
    Ready,
    /// The latest observation could not be measured because clocks were reversed.
    ClockSkew,
}

impl LatencyReadiness {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NoSamples => "NO_SAMPLES",
            Self::Warming => "WARMING",
            Self::Ready => "READY",
            Self::ClockSkew => "CLOCK_SKEW",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "NO_SAMPLES" => Some(Self::NoSamples),
            "WARMING" => Some(Self::Warming),
            "READY" => Some(Self::Ready),
            "CLOCK_SKEW" => Some(Self::ClockSkew),
            _ => None,
        }
    }
}

/// Versionable operator projection of a bounded latency window.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LatencyDistribution {
    pub current_us: Option<u64>,
    pub count: usize,
    pub capacity: usize,
    pub p50_us: Option<u64>,
    pub p95_us: Option<u64>,
    pub p99_us: Option<u64>,
    pub max_us: Option<u64>,
    pub readiness: LatencyReadiness,
    pub rejected_samples: u64,
}

/// Fixed-capacity latency sampler used by runtime stages.
pub struct LatencyWindow {
    capacity: usize,
    minimum_ready_samples: usize,
    samples: VecDeque<u64>,
    current_us: Option<u64>,
    latest_clock_skew: bool,
    rejected_samples: u64,
}

impl LatencyWindow {
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self::with_readiness(capacity, capacity.clamp(1, 20))
    }

    #[must_use]
    pub fn with_readiness(capacity: usize, minimum_ready_samples: usize) -> Self {
        Self {
            capacity,
            minimum_ready_samples: minimum_ready_samples.max(1),
            samples: VecDeque::with_capacity(capacity),
            current_us: None,
            latest_clock_skew: false,
            rejected_samples: 0,
        }
    }

    pub fn observe(&mut self, latency_us: u64) {
        self.current_us = Some(latency_us);
        self.latest_clock_skew = false;
        if self.capacity == 0 {
            return;
        }
        if self.samples.len() == self.capacity {
            let _ = self.samples.pop_front();
        }
        self.samples.push_back(latency_us);
    }

    pub fn observe_clock_skew(&mut self) {
        self.current_us = None;
        self.latest_clock_skew = true;
        self.rejected_samples = self.rejected_samples.saturating_add(1);
    }

    #[must_use]
    pub fn summary(&self) -> LatencySummary {
        if self.samples.is_empty() {
            return LatencySummary {
                count: 0,
                p50_us: 0,
                p95_us: 0,
                p99_us: 0,
                max_us: 0,
            };
        }
        let mut sorted = self.samples.iter().copied().collect::<Vec<_>>();
        sorted.sort_unstable();
        let percentile = |percent: usize| {
            let index = ((sorted.len() - 1) * percent).div_ceil(100);
            sorted[index]
        };
        LatencySummary {
            count: sorted.len(),
            p50_us: percentile(50),
            p95_us: percentile(95),
            p99_us: percentile(99),
            max_us: *sorted.last().expect("non-empty samples"),
        }
    }

    #[must_use]
    pub fn distribution(&self) -> LatencyDistribution {
        let summary = self.summary();
        let has_samples = summary.count > 0;
        let readiness = if self.latest_clock_skew {
            LatencyReadiness::ClockSkew
        } else if !has_samples {
            LatencyReadiness::NoSamples
        } else if summary.count < self.minimum_ready_samples {
            LatencyReadiness::Warming
        } else {
            LatencyReadiness::Ready
        };
        LatencyDistribution {
            current_us: self.current_us,
            count: summary.count,
            capacity: self.capacity,
            p50_us: has_samples.then_some(summary.p50_us),
            p95_us: has_samples.then_some(summary.p95_us),
            p99_us: has_samples.then_some(summary.p99_us),
            max_us: has_samples.then_some(summary.max_us),
            readiness,
            rejected_samples: self.rejected_samples,
        }
    }
}

#[cfg(test)]
#[path = "telemetry_spec.rs"]
mod spec;
