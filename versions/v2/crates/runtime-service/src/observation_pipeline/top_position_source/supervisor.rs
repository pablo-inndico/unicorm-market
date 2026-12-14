//! One F3 lane owns blocking source lifecycle; control publication only tries.
use super::*;
use super::{
    control::{AssessmentClock, CaptureAuthority, TopPositionPlan},
    controller::Controller,
    factory::TopSamplerFactory,
    retirement::RetirementSummary,
};
use crate::observation_pipeline::mapper::ObservationWorkItem;
use std::{
    sync::Condvar,
    thread::{self, JoinHandle},
    time::Duration,
};
#[derive(Default)]
pub(super) struct Mailbox {
    pub(super) plan: Option<TopPositionPlan>,
    pub(super) fallback: Option<ObservationWorkItem>,
    pub(super) sent: bool,
}
pub(super) struct Shared {
    pub(super) mailbox: Mutex<Mailbox>,
    pub(super) changed: Condvar,
    running: AtomicBool,
    pub(super) connected: AtomicBool,
    pub(super) clock: Arc<AssessmentClock>,
    terminal: Mutex<Option<RetirementSummary>>,
}
pub(in crate::observation_pipeline) struct TopPositionSupervisor {
    pub(super) authority: Arc<CaptureAuthority>,
    pub(super) shared: Arc<Shared>,
    pub(super) worker: Mutex<Option<JoinHandle<()>>>,
    pub(super) start_failed: bool,
    pub(in crate::observation_pipeline) access: super::access::SharedAccess,
}
impl TopPositionSupervisor {
    pub(in crate::observation_pipeline) fn start(factory: Arc<dyn TopSamplerFactory>) -> Self {
        let mut service = Self::without_lane();
        service.shared.running.store(true, Ordering::Release);
        service.shared.connected.store(true, Ordering::Release);
        let shared = service.shared.clone();
        let authority = service.authority.clone();
        let access = service.access.clone();
        match thread::Builder::new()
            .name("v2-top-position".into())
            .stack_size(2 * 1024 * 1024)
            .spawn(move || run(shared, authority, factory, access))
        {
            Ok(worker) => {
                *service.worker.get_mut().unwrap() = Some(worker);
                service.start_failed = false;
            }
            Err(_) => {
                service.shared.running.store(false, Ordering::Release);
                service.shared.connected.store(false, Ordering::Release);
            }
        }
        service
    }
    pub(in crate::observation_pipeline) fn without_lane() -> Self {
        Self {
            authority: Arc::new(CaptureAuthority::default()),
            access: Default::default(),
            shared: Arc::new(Shared {
                mailbox: Mutex::new(Mailbox::default()),
                changed: Condvar::new(),
                running: AtomicBool::new(false),
                connected: AtomicBool::new(false),
                clock: Arc::new(AssessmentClock::default()),
                terminal: Mutex::new(None),
            }),
            worker: Mutex::new(None),
            start_failed: true,
        }
    }

    pub(in crate::observation_pipeline) fn observe(&self, enabled: bool) {
        self.authority.observe(enabled);
        self.shared.changed.notify_one();
    }
    /// Never joins on the control/canonical caller. A panic must finish teardown
    /// before fallback may exclusively allocate from the source clock.
    pub(super) fn lane_exited(&self) -> bool {
        !self.shared.connected.load(Ordering::Acquire)
            && self
                .worker
                .try_lock()
                .is_ok_and(|h| h.as_ref().is_none_or(JoinHandle::is_finished))
    }
    pub(in crate::observation_pipeline) fn stop(&self) -> RetirementSummary {
        self.shared.running.store(false, Ordering::Release);
        self.shared.changed.notify_one();
        let joined = self
            .worker
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
            .is_none_or(|h| h.join().is_ok());
        let mut terminal = self
            .shared
            .terminal
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let mut summary = terminal.unwrap_or(RetirementSummary {
            generation: self.shared.clock.generation(),
            classified: true,
            complete: self.start_failed,
            unknown_incidents: u64::from(!self.start_failed),
            ..Default::default()
        });
        if !joined {
            summary.complete = false;
            summary.shutdown_failed = true;
            summary.unknown_incidents = summary.unknown_incidents.max(1);
        }
        *terminal = Some(summary);
        summary
    }
}
impl Drop for TopPositionSupervisor {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
struct ExitGuard(Arc<Shared>);
impl Drop for ExitGuard {
    fn drop(&mut self) {
        let mailbox = self.0.mailbox.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(plan) = mailbox.plan.as_ref() {
            plan.data_gate.close();
            plan.io_gate.close();
            if self.0.running.load(Ordering::Acquire) {
                if let Some(ingress) = plan.ingress.as_ref() {
                    ingress.invalidate_top_position();
                }
            }
        }
        self.0.connected.store(false, Ordering::Release);
    }
}
fn run(
    shared: Arc<Shared>,
    authority: Arc<CaptureAuthority>,
    factory: Arc<dyn TopSamplerFactory>,
    access: super::access::SharedAccess,
) {
    let _exit = ExitGuard(shared.clone()); // Drops AFTER Controller, including unwind.
    let mut controller =
        Controller::with_clock(factory, authority.clone(), shared.clock.clone(), access);
    while shared.running.load(Ordering::Acquire) {
        let plan = {
            let Ok(mut mailbox) = shared.mailbox.lock() else {
                break;
            };
            let epoch = authority.token();
            if let Some(old) = mailbox.plan.as_ref().filter(|p| p.capture_epoch != epoch) {
                old.data_gate.close();
                old.io_gate.close();
                mailbox.plan = Some(TopPositionPlan::new(
                    old.settings.clone(),
                    epoch,
                    old.ingress.clone(),
                ));
                mailbox.fallback = None;
                mailbox.sent = false;
            }
            mailbox.plan.clone()
        };
        let wait_ms = if plan.as_ref().is_some_and(TopPositionPlan::eligible) {
            2
        } else {
            100
        };
        if let Some(plan) = plan {
            controller.update_target(plan);
            controller.tick_with_clock(crate::now_us);
        }
        let Ok(mailbox) = shared.mailbox.lock() else {
            break;
        };
        let _ = shared
            .changed
            .wait_timeout(mailbox, Duration::from_millis(wait_ms));
    }
    let summary = controller.stop();
    *shared.terminal.lock().unwrap_or_else(|p| p.into_inner()) = Some(summary);
}

#[cfg(test)]
impl TopPositionSupervisor {
    pub(in crate::observation_pipeline) fn stop_complete_for_test(&self) -> bool {
        self.stop().complete
    }
}
