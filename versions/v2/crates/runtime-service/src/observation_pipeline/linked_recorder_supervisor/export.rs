use super::{LinkedRecorderSupervisor, worker::SupervisorState};
impl TryFrom<&LinkedRecorderSupervisor>
    for crate::observation_pipeline::continuation_export::Status
{
    type Error = ();
    fn try_from(value: &LinkedRecorderSupervisor) -> Result<Self, ()> {
        value.export.as_ref().and_then(|c| c.status()).ok_or(())
    }
}
impl LinkedRecorderSupervisor {
    /// Borrow only from a live actual child; no route exists for root=None.
    pub(in crate::observation_pipeline) fn export_route(
        &self,
    ) -> Option<&std::sync::Arc<crate::observation_pipeline::continuation_export::Control>> {
        self.export.as_ref().filter(|c| c.is_live())
    }
}
impl SupervisorState {
    pub(super) fn export_ready(&mut self) {
        if let (Some(export), Some(capture)) = (self.export.as_ref(), self.active_capture.as_ref())
        {
            export.ready(capture);
        }
    }
    pub(super) fn export_tick(&mut self) {
        self.export_ready();
        if let Some(export) = self.export.as_mut() {
            export.tick(&self.root, self.active_capture.as_ref(), &self.running);
        }
    }
    pub(super) fn export_retire(&mut self) -> bool {
        self.export.as_mut().is_none_or(|export| {
            export.retire(
                !self.running.load(std::sync::atomic::Ordering::Acquire)
                    || self.faulted.load(std::sync::atomic::Ordering::Acquire),
            )
        })
    }
}
