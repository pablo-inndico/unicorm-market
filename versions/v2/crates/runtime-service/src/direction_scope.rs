//! Scope changes retire every unflushed event and rolling window together.
use super::*;

impl DirectionOwner {
    pub(crate) fn reject_foreign(&self) {
        self.counters.foreign.fetch_add(1, Ordering::Relaxed);
    }

    /// Pin warmup and all derived observations to the applied instrument and revision.
    pub(crate) fn bind_scope(
        &mut self,
        applied: &v2_runtime_core::SharedSettingsSnapshot,
        symbol: &str,
    ) -> bool {
        if applied.pair().as_str() != symbol {
            self.reject_foreign();
            return false;
        }
        if let Some((current, _)) = &self.applied {
            if Arc::ptr_eq(current, applied) {
                if self.scope_unpublished
                    && let (Some(tally), Some((_, key))) = (&self.tally, &self.applied)
                {
                    self.scope_unpublished = !tally.set_scope(key);
                }
                return true;
            }
            if applied.revision() <= current.revision() {
                let compatible = applied.revision() == current.revision()
                    && applied.fingerprint() == current.fingerprint();
                if !compatible {
                    self.reject_foreign();
                }
                return compatible;
            }
            self.ordered = Ordered::new(&self.settings);
            self.state = RollingState::new(&self.settings);
            self.last_instant_us = None;
            self.clock = None;
            self.last_observation_us = 0;
            self.generation = None;
        }
        let key: Arc<str> = v2_direction_host::measurement_scope(applied, &self.settings).into();
        if let Some(flow) = &mut self.flow {
            flow.bind_scope(Arc::clone(&key));
        }
        self.scope_unpublished = self.tally.as_ref().is_some_and(|t| !t.set_scope(&key));
        self.applied = Some((Arc::clone(applied), key));
        true
    }

    /// Context ticks carry the applied revision even when a market source is silent.
    pub(crate) fn checkpoint(
        &mut self,
        applied: &v2_runtime_core::SharedSettingsSnapshot,
        received: u64,
    ) {
        if self.bind_scope(applied, applied.pair().as_str()) {
            self.flush_due();
            // Unreleased market events retain their own observation authority.
            if self.wait_for_order().is_none() {
                self.idle(received);
            }
        }
    }
}
