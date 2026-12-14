//! Same full Settings handoff and bounded family-local lane failure publication.
use super::{control::PositioningPlan, supervisor::PositioningSupervisor, *};
use crate::observation_pipeline::{ObservationPipeline, ingress::ObservationIngress, mapper};
use v2_market_observation::positioning::quality::GlobalAccountQualityKind as K;
impl ObservationPipeline {
    pub(crate) fn observe_capture(&self, enabled: bool) {
        self.positioning_supervisor.observe(enabled);
        self.top_account_supervisor.observe(enabled);
        self.top_position_supervisor.observe(enabled);
    }
    /// A busy observer never changes canonical polling's continuation decision.
    pub(crate) fn maintain_positioning(&self, settings: SharedSettingsSnapshot) -> bool {
        let ingress = {
            let Ok(current) = self.active.try_read() else {
                return false;
            };
            let Some(plan) = current
                .as_ref()
                .filter(|p| Arc::ptr_eq(&p.settings, &settings))
            else {
                return false;
            };
            plan.active
                .as_ref()
                .filter(|p| !p.unavailable())
                .map(|p| p.ingress.clone())
        };
        let _ = self.maintain_top_account(settings.clone());
        let _ = self.maintain_top_position(settings.clone());
        self.positioning_supervisor.publish(settings, ingress)
    }
}
impl PositioningSupervisor {
    pub(super) fn publish(
        &self,
        settings: SharedSettingsSnapshot,
        ingress: Option<ObservationIngress>,
    ) -> bool {
        let mut mailbox = match self.shared.mailbox.try_lock() {
            Ok(m) => m,
            Err(std::sync::TryLockError::WouldBlock) => return false,
            Err(std::sync::TryLockError::Poisoned(p)) => {
                if let Some(plan) = p.into_inner().plan.as_ref() {
                    plan.data_gate.close();
                    plan.io_gate.close();
                    if let Some(i) = plan.ingress.as_ref() {
                        i.invalidate_positioning();
                    }
                }
                if let Some(i) = ingress {
                    i.invalidate_positioning();
                }
                return false;
            }
        };
        let epoch = self.authority.token();
        let same = mailbox.plan.as_ref().is_some_and(|p| {
            !p.data_gate.is_closed()
                && Arc::ptr_eq(&p.settings, &settings)
                && p.capture_epoch == epoch
                && match (&p.ingress, &ingress) {
                    (None, None) => true,
                    (Some(a), Some(b)) => a.same_positioning_target(b),
                    _ => false,
                }
        });
        if !same {
            if settings_bytes(&settings).map_or(true, |n| n > SETTINGS_BYTES) {
                if let Some(old) = mailbox.plan.as_ref() {
                    old.data_gate.close();
                    old.io_gate.close();
                }
                if let Some(i) = ingress {
                    i.invalidate_positioning();
                }
                self.shared.changed.notify_one();
                return false;
            }
            let mut plan = PositioningPlan::new(settings, epoch, ingress);
            if let Some(old) = mailbox.plan.as_ref() {
                old.data_gate.close();
                if old.same_io(&plan) && !old.io_gate.is_closed() {
                    plan.io_gate = old.io_gate.clone();
                } else {
                    old.io_gate.close();
                }
            }
            mailbox.plan = Some(plan);
            mailbox.fallback = None;
            mailbox.sent = false;
        }
        drop(mailbox);
        self.shared.changed.notify_one();
        if self.lane_exited() {
            self.publish_lane_failure(crate::now_us());
        }
        true
    }
    pub(super) fn publish_lane_failure(&self, now: u64) {
        if !self.lane_exited() {
            return;
        }
        let Ok(mut mailbox) = self.shared.mailbox.try_lock() else {
            return;
        };
        if let Some(plan) = mailbox.plan.as_mut().filter(|p| p.data_gate.is_closed()) {
            plan.data_gate = Default::default();
        }
        let Some(plan) = mailbox.plan.clone() else {
            return;
        };
        if mailbox.sent
            || !self.authority.matches(plan.capture_epoch)
            || !plan
                .settings
                .candidate()
                .observation_policy
                .global_account_ratio_sampler
        {
            return;
        }
        let Some(ingress) = plan.ingress.as_ref() else {
            return;
        };
        if mailbox.fallback.is_none() {
            if self.shared.clock.generation() == 0 && self.shared.clock.advance().is_none() {
                ingress.invalidate_positioning();
                return;
            }
            let Some(seq) = self.shared.clock.next() else {
                ingress.invalidate_positioning();
                return;
            };
            let kind = if plan.settings.schema_version() < 9 {
                K::PolicyUpgradeRequired
            } else if !plan.eligible() {
                K::Stopped
            } else if self.start_failed {
                K::RuntimeStartFailed
            } else {
                K::WorkerDisconnected
            };
            mailbox.fallback = super::mapping::simple(
                &plan.settings,
                self.shared.clock.generation(),
                seq,
                now,
                kind,
                0,
            )
            .and_then(|o| mapper::direct_work_item(o, &plan.settings));
        }
        // A replacement plan closes this exact gate; capture has its own RMW.
        let Some(_lease) = plan.enter(&self.authority) else {
            return;
        };
        if let Some(item) = mailbox.fallback.take() {
            match ingress.try_publish_positioning(item) {
                Ok(()) => mailbox.sent = true,
                Err((_, item)) => mailbox.fallback = Some(item),
            }
        }
    }
}
