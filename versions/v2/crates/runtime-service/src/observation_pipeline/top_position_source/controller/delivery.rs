use super::super::retirement::{Disposition, TerminalEntry};
use super::*;

impl Controller {
    pub(super) fn admit_plan_turn(&mut self, plan: &TopPositionPlan) -> bool {
        if self.authority.failed() {
            if let Some(ingress) = plan.ingress.as_ref() {
                ingress.invalidate_top_position();
            }
        }
        if !self.authority.matches(plan.capture_epoch) {
            self.retire_active(false);
            self.finish_retirement();
            return false;
        }
        // Identity-only publication revokes delivery, while its I/O gate remains
        // shared with the replacement. Wait for that plan without retiring I/O.
        !plan.data_gate.is_closed()
    }

    pub(super) fn prepare(
        &mut self,
        observation: Option<TypedObservation>,
        settings: &SharedSettingsSnapshot,
        claim: Claim,
    ) {
        let item =
            observation.and_then(|o| super::super::super::mapper::direct_work_item(o, settings));
        if let Some(item) = item {
            if let v2_market_observation::ObservationPayload::TopTraderPositionQuality(q) =
                item.observation.payload
            {
                if q.kind == K::AccessRejected {
                    let fact = v2_market_observation::positioning::top_position::snapshot::TopTraderPositionQualityFact { header:item.observation.header, details:q };
                    self.marker_sent = false;
                    if !self.access.retain(fact) {
                        self.refusal_pending = Some(fact);
                    }
                }
            }
            self.pending = Some(Pending::Ready { item, claim });
        } else {
            self.fail_unknown();
        }
    }
    pub(super) fn flush(&mut self, now: u64, observe: &mut impl FnMut()) {
        if matches!(self.pending, Some(Pending::Raw(_))) {
            let Some(Pending::Raw(response)) = self.pending.take() else {
                unreachable!()
            };
            let Some(active) = self.active.as_ref() else {
                self.fail_unknown();
                return;
            };
            let settings = match active.custody.peek_response(&response) {
                Ok(settings) => settings,
                Err(PendingError::Busy) => {
                    self.pending = Some(Pending::Raw(response));
                    return;
                }
                Err(_) => {
                    self.fail_unknown();
                    return;
                }
            };
            let Some(plan) = self.target.clone() else {
                self.pending = Some(Pending::Raw(response));
                return;
            };
            if !Arc::ptr_eq(&settings, &plan.settings) {
                match self
                    .active
                    .as_ref()
                    .unwrap()
                    .custody
                    .acknowledge_response(&response)
                {
                    Ok(()) => self.record_terminal(TerminalEntry::response(
                        response,
                        Disposition::SettingsSuperseded,
                    )),
                    Err(PendingError::Busy) => self.pending = Some(Pending::Raw(response)),
                    Err(_) => self.fail_unknown(),
                }
                return;
            }
            // Exhaustion may retire synchronously: keep this held response
            // visible so it receives ShutdownRetired before custody.retire.
            self.pending = Some(Pending::Raw(response));
            let Some(seq) = self.next_assessment() else {
                return;
            };
            let observation = super::super::mapping::response(response, &settings, seq, now);
            self.prepare(observation, &settings, Claim::Response(response));
        }
        let Some(pending) = self.pending.take() else {
            return;
        };
        let Pending::Ready { item, claim } = pending else {
            self.pending = Some(pending);
            self.finish_ack();
            return;
        };
        let Some(plan) = self.target.clone() else {
            self.pending = Some(Pending::Ready { item, claim });
            return;
        };
        if !Arc::ptr_eq(&item.settings, &plan.settings) {
            self.pending = Some(Pending::Ready { item, claim });
            self.dispose_pending_scope();
            return;
        }
        let Some(_lease) = plan.enter(&self.authority) else {
            self.pending = Some(Pending::Ready { item, claim });
            return;
        };
        let Some(ingress) = plan.ingress.as_ref() else {
            self.pending = Some(Pending::Ready { item, claim });
            return;
        };
        match ingress.try_publish_top_position(item) {
            Ok(()) => {
                self.pending = Some(Pending::Accepted(claim));
                observe();
                self.finish_ack();
            }
            Err((_, item)) => self.pending = Some(Pending::Ready { item, claim }),
        }
    }
    pub(super) fn finish_ack(&mut self) -> bool {
        let Some(Pending::Accepted(claim)) = self.pending.as_ref() else {
            return true;
        };
        let claim = *claim;
        let result = match claim {
            Claim::Unbound => Ok(()),
            Claim::Response(r) => self
                .active
                .as_ref()
                .ok_or(PendingError::Identity)
                .and_then(|a| a.custody.acknowledge_response(&r)),
            Claim::Notice { request, outcome } => self
                .active
                .as_ref()
                .ok_or(PendingError::Identity)
                .and_then(|a| a.custody.acknowledge_notice(request, outcome)),
        };
        match result {
            Ok(()) => {
                self.pending = None;
                true
            }
            Err(PendingError::Busy) => false,
            Err(_) => {
                self.fail_unknown();
                self.retire_active(true);
                self.finish_retirement();
                false
            }
        }
    }
    pub(super) fn dispose_notice(&mut self, notice: CustodiedNotice) {
        match self
            .active
            .as_ref()
            .unwrap()
            .custody
            .acknowledge_notice(notice.request, notice.outcome)
        {
            Ok(()) => {
                let mut entry = TerminalEntry::outcome(notice.request, Some(notice.outcome));
                entry.disposition = Disposition::SettingsSuperseded;
                self.record_terminal(entry);
            }
            Err(PendingError::Busy) => {
                // Still billed in custody; retry this exact terminal notice next turn.
            }
            Err(_) => self.fail_unknown(),
        }
    }
    fn dispose_pending_scope(&mut self) {
        let Some(Pending::Ready { item, claim }) = self.pending.take() else {
            return;
        };
        let (result, entry) = match claim {
            Claim::Unbound => return,
            Claim::Response(r) => (
                self.active
                    .as_ref()
                    .unwrap()
                    .custody
                    .acknowledge_response(&r),
                TerminalEntry::response(r, Disposition::SettingsSuperseded),
            ),
            Claim::Notice { request, outcome } => {
                let mut e = TerminalEntry::outcome(request, Some(outcome));
                e.disposition = Disposition::SettingsSuperseded;
                (
                    self.active
                        .as_ref()
                        .unwrap()
                        .custody
                        .acknowledge_notice(request, outcome),
                    e,
                )
            }
        };
        match result {
            Ok(()) => self.record_terminal(entry),
            Err(PendingError::Busy) => self.pending = Some(Pending::Ready { item, claim }),
            Err(_) => self.fail_unknown(),
        }
    }
    fn record_terminal(&mut self, entry: TerminalEntry) {
        if !self.ledger.begin(entry.request.sampler_generation) || !self.ledger.append(entry) {
            self.fail_unknown();
        }
        self.ledger.finish(0, false);
    }
}

impl Controller {
    /// Preserve the existing poll/status order; sample time after acquisition.
    pub(super) fn service_source(
        &mut self,
        plan: &TopPositionPlan,
        acquire_now: &mut impl FnMut() -> u64,
        observe: &mut impl FnMut(),
    ) {
        match self.active.as_mut().unwrap().sampler.poll() {
            Ok(Some(response)) => {
                self.pending = Some(Pending::Raw(response));
                self.flush(acquire_now(), observe);
                return;
            }
            Ok(None) => {}
            Err(()) => {
                self.fail(K::WorkerDisconnected, 0);
                self.retire_active(false);
                return;
            }
        }
        let mut status = self.active.as_ref().unwrap().sampler.status();
        status.unavailable_reason = None;
        if self.seen_status.as_ref() != Some(&status) {
            let Some(seq) = self.next_assessment() else {
                return;
            };
            let observation =
                super::super::mapping::status(&status, &plan.settings, seq, acquire_now());
            self.seen_status = Some(status);
            self.prepare(observation, &plan.settings, Claim::Unbound);
            self.flush(acquire_now(), observe);
        }
    }
}
