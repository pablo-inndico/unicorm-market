use super::*;
use crate::observation_pipeline::owner::state::OwnerState;
use std::sync::{Arc, atomic::Ordering};
impl OwnerState {
    /// Only the existing actor between completed units; no storage or wait.
    pub(in crate::observation_pipeline::owner) fn service_continuation_export(&self) {
        let Some(route) = self.supervisor.export_route() else {
            return;
        };
        #[cfg(test)]
        if let Some(probe) = self.cache.probe_for_test() {
            probe.attach_export_route(route);
        }
        if !self.running.load(Ordering::Acquire) || self.ingress.is_closed() {
            route.cancel();
            return;
        }
        route.observe_parent();
        route.capture(self.running.clone(), |intent| {
            if !Arc::ptr_eq(&intent.settings, &self.settings) {
                return Err("export parent Settings mismatch");
            }
            let matches = self
                .recorder
                .recorder
                .as_ref()
                .is_some_and(|r| r.base_capture_run_id() == intent.capture.as_ref());
            if !matches
                || self.current.is_some()
                || self.current_audit.is_some()
                || self.losses.is_some()
                || self.timer_active
            {
                return Ok(None);
            }
            crate::observation_pipeline::continuation_export::check_budget(&self.settings, route)?;
            let capture = ParentCapture::try_from(self).map_err(|_| "parent capture rejected")?;
            #[cfg(test)]
            if let Some(probe) = self.cache.probe_for_test() {
                probe.note_parent_header(capture.as_ref());
            }
            Ok(Some(capture))
        });
    }
}
