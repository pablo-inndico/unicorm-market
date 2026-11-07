use super::*;
use crate::observation_pipeline::rpi_depth_status::RpiDepthRuntimeSnapshot;

impl RpiDepthPlanPublishOutcome {
    pub(crate) const fn is_admitted(self) -> bool {
        matches!(self, Self::Published | Self::Replaced)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct RpiDepthPlanMailboxSnapshot {
    pub(crate) capacity: usize,
    pub(crate) depth: usize,
    pub(crate) replacements: u64,
    pub(crate) contention: u64,
}

impl RpiDepthPlanSender {
    pub(crate) fn snapshot(&self) -> RpiDepthPlanMailboxSnapshot {
        RpiDepthPlanMailboxSnapshot {
            capacity: 1,
            depth: self.0.depth.load(Ordering::Acquire),
            replacements: self.0.replacements.load(Ordering::Relaxed),
            contention: self.0.contention.load(Ordering::Relaxed),
        }
    }
}

impl RpiDepthSupervisor {
    pub(crate) fn start(factory: Arc<dyn RpiDepthTransportFactory>) -> Self {
        Self::start_linked(
            factory,
            RpiDepthRecorderContext::linked(std::path::PathBuf::new(), None),
        )
    }

    pub(crate) fn wait_for_revision(&self, revision: u64, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if self.applied_revision.load(Ordering::Acquire) == revision {
                return true;
            }
            thread::sleep(Duration::from_millis(1));
        }
        false
    }

    pub(crate) fn rpi_snapshot(&self) -> Option<RpiDepthRuntimeSnapshot> {
        self.cache.snapshot()
    }

    pub(crate) fn publish_snapshot_for_test(&self, snapshot: RpiDepthRuntimeSnapshot) -> bool {
        self.cache.try_publish(snapshot)
    }

    pub(crate) fn with_cache_write_lock_for_test<T>(
        &self,
        operation: impl FnOnce(&mut Option<Arc<RpiDepthRuntimeSnapshot>>) -> T,
    ) -> T {
        self.cache.with_write_lock(operation)
    }
}
