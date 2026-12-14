//! One F3 controller; external lifecycle work stays on its dedicated lane.
use super::super::mapper::ObservationWorkItem;
use super::{
    control::{AssessmentClock, CaptureAuthority, TopPositionPlan},
    factory::{CaptureCustody, TopSampler, TopSamplerFactory},
    pending::PendingError,
    retirement::{RetirementLedger, RetirementSummary},
    *,
};
use v2_market_data_binance::SampledWorkerStatus;
use v2_market_observation::{
    TypedObservation, positioning::top_position::quality::TopTraderPositionQualityKind as K,
};
mod access;
mod delivery;
mod retire;
#[cfg(test)]
mod test_support;
struct Active {
    sampler: Box<dyn TopSampler>,
    custody: Arc<TopPositionCustody>,
    settings: SharedSettingsSnapshot,
    epoch: u64,
    io_gate: super::super::ingress::gate::PublicationGate,
}
struct Retiring {
    custody: Arc<TopPositionCustody>,
    shutdown_failed: bool,
    unknown: u64,
    accepted_unacked: Option<Claim>,
}
struct Failure {
    settings: SharedSettingsSnapshot,
    epoch: u64,
    kind: K,
    unknown: u64,
}
#[derive(Clone, Copy)]
enum Claim {
    Response(Response),
    Notice {
        request: Request,
        outcome: CustodyOutcome,
    },
    Unbound,
}
#[allow(
    clippy::large_enum_variant,
    reason = "One bounded item; no retry allocation."
)]
enum Pending {
    Raw(Response),
    Ready {
        item: ObservationWorkItem,
        claim: Claim,
    },
    Accepted(Claim),
}
pub(super) struct Controller {
    factory: Arc<dyn TopSamplerFactory>,
    access: super::access::SharedAccess,
    refusal_pending: Option<
        v2_market_observation::positioning::top_position::snapshot::TopTraderPositionQualityFact,
    >,
    authority: Arc<CaptureAuthority>,
    target: Option<TopPositionPlan>,
    active: Option<Active>,
    retiring: Option<Retiring>,
    pending: Option<Pending>,
    generation: u64,
    clock: Arc<AssessmentClock>,
    ledger: RetirementLedger,
    failure: Option<Failure>,
    seen_status: Option<SampledWorkerStatus>,
    marker_sent: bool,
}
impl Controller {
    pub(super) fn with_clock(
        factory: Arc<dyn TopSamplerFactory>,
        authority: Arc<CaptureAuthority>,
        clock: Arc<AssessmentClock>,
        access: super::access::SharedAccess,
    ) -> Self {
        Self {
            factory,
            access,
            refusal_pending: None,
            authority,
            target: None,
            active: None,
            retiring: None,
            pending: None,
            generation: 0,
            clock,
            ledger: RetirementLedger::new(),
            failure: None,
            seen_status: None,
            marker_sent: false,
        }
    }
    pub(super) fn update_target(&mut self, mut target: TopPositionPlan) {
        if let Some(old) = self.target.as_ref() {
            if old.same_target(&target) {
                return;
            }
            old.data_gate.close();
            if old.same_io(&target) && !old.io_gate.is_closed() {
                target.io_gate = old.io_gate.clone();
            } else {
                old.io_gate.close();
            }
        }
        self.target = Some(target);
        self.seen_status = None;
        self.marker_sent = false;
    }

    /// Assess acquired source outputs with a genuine post-acquisition clock.
    pub(super) fn tick_with_clock(&mut self, mut acquire_now: impl FnMut() -> u64) {
        let now = acquire_now();
        self.tick_current(now, &mut || {}, &mut acquire_now);
    }

    fn tick_current(
        &mut self,
        now: u64,
        observe: &mut impl FnMut(),
        acquire_now: &mut impl FnMut() -> u64,
    ) {
        if now == 0 {
            return;
        }
        if self.access.has_pending() {
            let Some(sequence) = self.next_assessment() else {
                return;
            };
            self.access.assess(sequence, now);
        }
        if let Some(fact) = self.refusal_pending {
            if !self.access.retain(fact) {
                return;
            }
            self.refusal_pending = None;
        }

        if matches!(self.pending, Some(Pending::Accepted(_))) && !self.finish_ack() {
            return;
        }
        if self.retiring.is_some() && !self.finish_retirement() {
            return;
        }
        let Some(plan) = self.target.clone() else {
            return;
        };
        if !self.admit_plan_turn(&plan) {
            return;
        }
        if self.service_access_block(acquire_now(), observe) {
            return;
        }
        if self
            .active
            .as_ref()
            .is_some_and(|a| a.custody.state.is_poisoned())
        {
            self.fail_unknown();
            self.retire_active(false);
            self.finish_retirement();
            return;
        }
        if let Some(active) = self.active.as_ref() {
            if !plan.eligible()
                || active.io_gate.is_closed()
                || active.epoch != plan.capture_epoch
                || !super::same_io(&active.settings, &plan.settings)
            {
                if !self.retire_active(false) || !self.finish_retirement() {
                    return;
                }
            } else if !Arc::ptr_eq(&active.settings, &plan.settings) {
                match active.custody.replace(plan.settings.clone()) {
                    Ok(()) => self.active.as_mut().unwrap().settings = plan.settings.clone(),
                    Err(Error::Unavailable) => return,
                    Err(_) => {
                        self.fail(K::RuntimeStartFailed, 0);
                        self.retire_active(false);
                        return;
                    }
                }
            }
        }
        if self.active.is_none() {
            if !plan
                .settings
                .candidate()
                .observation_policy
                .top_trader_position_ratio_sampler
            {
                return;
            }
            if self.generation == 0 && !plan.eligible() && !self.advance_generation() {
                return;
            }
            let kind = if plan.settings.schema_version() < 9 {
                Some((K::PolicyUpgradeRequired, 0))
            } else if !plan.eligible() {
                Some((K::Stopped, 0))
            } else {
                self.failure
                    .as_ref()
                    .filter(|f| {
                        f.epoch == plan.capture_epoch && Arc::ptr_eq(&f.settings, &plan.settings)
                    })
                    .map(|f| (f.kind, f.unknown))
            };
            if let Some((kind, unknown)) = kind {
                if self.pending.is_some() {
                    self.flush(acquire_now(), observe);
                    return;
                }
                if !self.marker_sent {
                    self.queue_marker(kind, unknown, now);
                    self.flush(acquire_now(), observe);
                }
                return;
            }
            self.failure = None;
            if !self.start_source(&plan, now) {
                return;
            }
            self.flush(acquire_now(), observe);
            return;
        }
        let active = self.active.as_ref().unwrap();
        match active.custody.health() {
            Ok(h) if h.fail_closed || h.retired => {
                self.fail(K::UnknownLineage, h.unknown_lineage_overflows.max(1));
                self.retire_active(false);
                return;
            }
            Ok(_) => {}
            Err(Error::Unavailable) => return,
            Err(_) => {
                self.fail_unknown();
                self.retire_active(false);
                return;
            }
        }
        if self.pending.is_some() {
            self.flush(acquire_now(), observe);
            return;
        }
        match self.active.as_ref().unwrap().custody.peek_notice() {
            Ok(Some(notice)) => {
                if !Arc::ptr_eq(&notice.settings, &plan.settings) {
                    self.dispose_notice(notice);
                    return;
                }
                let Some(seq) = self.next_assessment() else {
                    return;
                };
                let assessed_at = acquire_now();
                let observation = super::mapping::notice(&notice, seq, assessed_at);
                self.prepare(
                    observation,
                    &notice.settings,
                    Claim::Notice {
                        request: notice.request,
                        outcome: notice.outcome,
                    },
                );
                self.flush(acquire_now(), observe);
                return;
            }
            Ok(None) => {}
            Err(PendingError::Busy) => return,
            Err(_) => {
                self.fail_unknown();
                self.retire_active(false);
                return;
            }
        }
        self.service_source(&plan, acquire_now, observe);
    }
    #[cfg(test)]
    pub(super) fn custody(&self) -> Arc<TopPositionCustody> {
        self.active.as_ref().unwrap().custody.clone()
    }
}
impl Drop for Controller {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
