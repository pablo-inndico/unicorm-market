use std::collections::VecDeque;

const MAX_BUCKETS: usize = 1_024;

#[derive(Clone, Copy)]
struct LossBucket {
    start_us: u64,
    count: u64,
}

/// Fixed-memory, time-windowed count for observations evicted by a bounded
/// calculator. Boundary buckets are retained conservatively for at most one
/// bucket width so pressure is never understated.
pub(crate) struct RollingLossCount {
    window_us: u64,
    bucket_width_us: u64,
    buckets: VecDeque<LossBucket>,
}

impl RollingLossCount {
    pub(crate) fn new(window_us: u64) -> Self {
        let window_us = window_us.max(1);
        let bucket_width_us = window_us.div_ceil(MAX_BUCKETS as u64).max(1);
        Self {
            window_us,
            bucket_width_us,
            buckets: VecDeque::with_capacity(MAX_BUCKETS + 1),
        }
    }

    pub(crate) fn observe(&mut self, observed_at_us: u64) {
        self.prune(observed_at_us);
        let start_us = observed_at_us / self.bucket_width_us * self.bucket_width_us;
        if let Some(last) = self.buckets.back_mut()
            && last.start_us == start_us
        {
            last.count = last.count.saturating_add(1);
            return;
        }
        self.buckets.push_back(LossBucket { start_us, count: 1 });
        while self.buckets.len() > MAX_BUCKETS + 1 {
            self.buckets.pop_front();
        }
    }

    pub(crate) fn count_at(&self, now_us: u64) -> u64 {
        let cutoff = now_us.saturating_sub(self.window_us);
        self.buckets
            .iter()
            .filter(|bucket| bucket.start_us.saturating_add(self.bucket_width_us) > cutoff)
            .fold(0_u64, |total, bucket| total.saturating_add(bucket.count))
    }

    fn prune(&mut self, now_us: u64) {
        let cutoff = now_us.saturating_sub(self.window_us);
        while self
            .buckets
            .front()
            .is_some_and(|bucket| bucket.start_us.saturating_add(self.bucket_width_us) <= cutoff)
        {
            self.buckets.pop_front();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sustained_pressure_ages_old_losses_without_unbounded_history() {
        let mut losses = RollingLossCount::new(1_000);
        for time in 0..10_000 {
            losses.observe(time);
        }
        assert!(losses.buckets.len() <= MAX_BUCKETS + 1);
        assert_eq!(losses.count_at(9_999), 1_001);
        assert_eq!(losses.count_at(11_000), 0);
    }
}
