use super::super::retirement::{Disposition, RETIREMENT_CAPACITY, TerminalEntry};
use super::*;
impl Controller {
    pub(super) fn retire_active(&mut self, force: bool) -> bool {
        let Some(active) = self.active.as_ref() else {
            return true;
        };
        active.io_gate.close();
        let mut accepted_unacked = None;
        if let Some(pending) = self.pending.as_ref() {
            let response = match pending {
                Pending::Raw(r) => Some(*r),
                Pending::Ready {
                    claim: Claim::Response(r),
                    ..
                } => Some(*r),
                _ => None,
            };
            if let Some(response) = response {
                match active.custody.mark_response_retired(response) {
                    Ok(()) => {}
                    Err(PendingError::Busy) if !force => return false,
                    Err(_) => active.custody.unknown(),
                }
            }
            if let Pending::Accepted(claim) = pending {
                accepted_unacked = Some(*claim);
                active.custody.unknown();
            }
        }
        self.pending = None;
        let mut active = self.active.take().unwrap();
        let shutdown_failed = active.sampler.shutdown().is_err();
        active.custody.retire();
        self.ledger.begin(self.generation);
        if let Some(claim) = accepted_unacked {
            let entry = match claim {
                Claim::Response(r) => Some(TerminalEntry::response(r, Disposition::Accepted)),
                Claim::Notice { request, outcome } => {
                    let mut e = TerminalEntry::outcome(request, Some(outcome));
                    e.disposition = Disposition::Accepted;
                    Some(e)
                }
                Claim::Unbound => None,
            };
            if let Some(entry) = entry {
                self.ledger.append(entry);
            }
        }
        self.retiring = Some(Retiring {
            custody: active.custody,
            shutdown_failed,
            unknown: 0,
            accepted_unacked,
        });
        true
    }
    pub(super) fn finish_retirement(&mut self) -> bool {
        let Some(retiring) = self.retiring.as_mut() else {
            return true;
        };
        match retiring.custody.health() {
            Ok(h) => {
                retiring.unknown = retiring.unknown.max(h.unknown_lineage_overflows);
            }
            Err(_) => {
                retiring.unknown = retiring.unknown.max(1);
            }
        }
        for _ in 0..RETIREMENT_CAPACITY {
            match retiring.custody.take_retired_binding() {
                Ok(Some(binding)) => {
                    let entry = TerminalEntry::outcome(binding.request, binding.outcome);
                    if let Some(claim) = retiring.accepted_unacked {
                        let request = match claim {
                            Claim::Response(r) => Some(top_position_response_request(&r)),
                            Claim::Notice { request, .. } => Some(request),
                            Claim::Unbound => None,
                        };
                        if request == Some(binding.request) {
                            continue; // Already retained even when the custody lock is poisoned.
                        }
                    }
                    self.ledger.append(entry);
                }
                Ok(None) => {
                    let retiring = self.retiring.take().unwrap();
                    self.ledger
                        .finish(retiring.unknown, retiring.shutdown_failed);
                    return true;
                }
                Err(PendingError::Busy) => return false,
                Err(_) => {
                    let retiring = self.retiring.take().unwrap();
                    self.ledger
                        .finish(retiring.unknown.max(1), retiring.shutdown_failed);
                    return true;
                }
            }
        }
        // Exactly the work budget is not evidence that another binding remains.
        match self
            .retiring
            .as_ref()
            .unwrap()
            .custody
            .take_retired_binding()
        {
            Ok(None) => {
                let r = self.retiring.take().unwrap();
                self.ledger.finish(r.unknown, r.shutdown_failed);
                true
            }
            Ok(Some(binding)) => {
                self.ledger
                    .append(TerminalEntry::outcome(binding.request, binding.outcome));
                false
            }
            Err(PendingError::Busy) => false,
            Err(_) => {
                let r = self.retiring.take().unwrap();
                self.ledger.finish(r.unknown.max(1), r.shutdown_failed);
                true
            }
        }
    }
    pub(in crate::observation_pipeline::top_position_source) fn stop(
        &mut self,
    ) -> RetirementSummary {
        if matches!(self.pending, Some(Pending::Accepted(_))) {
            self.finish_ack();
        }
        self.retire_active(true);
        if !self.finish_retirement() {
            let retiring = self.retiring.take();
            let unknown = retiring.as_ref().map_or(1, |r| r.unknown.max(1));
            let failed = retiring.is_some_and(|r| r.shutdown_failed);
            self.ledger.finish(unknown, failed);
        }
        if let Some(plan) = self.target.as_ref() {
            plan.io_gate.close();
            plan.data_gate.close();
        }
        self.ledger.summary()
    }
}

impl Controller {
    pub(super) fn start_source(&mut self, plan: &TopPositionPlan, now: u64) -> bool {
        if self.access.blocked() {
            self.fail(K::Stopped, 0);
            return false;
        }
        if !self.advance_generation() {
            return false;
        }
        let Ok(custody) = TopPositionCustody::with_access(
            plan.settings.clone(),
            self.generation,
            self.access.clone(),
        ) else {
            self.fail(K::StartFailed, 0);
            return false;
        };
        let custody = Arc::new(custody);
        let port = Arc::new(CaptureCustody {
            inner: custody.clone(),
            authority: self.authority.clone(),
            epoch: plan.capture_epoch,
            gate: plan.io_gate.clone(),
        });
        match self.factory.start(&plan.settings, self.generation, port) {
            Ok(sampler) => {
                self.active = Some(Active {
                    sampler,
                    custody,
                    settings: plan.settings.clone(),
                    epoch: plan.capture_epoch,
                    io_gate: plan.io_gate.clone(),
                })
            }
            Err(reason) => {
                custody.retire();
                self.ledger.begin(self.generation);
                self.retiring = Some(Retiring {
                    custody,
                    shutdown_failed: false,
                    unknown: 0,
                    accepted_unacked: None,
                });
                self.finish_retirement();
                let unknown = self.ledger.summary().unknown_incidents;
                self.fail(
                    if unknown > 0 {
                        K::UnknownLineage
                    } else if matches!(
                        reason,
                        super::super::factory::StartFailure::MissingCredential
                    ) {
                        K::MissingCredential
                    } else {
                        K::StartFailed
                    },
                    unknown,
                );
                return false;
            }
        }
        self.queue_marker(K::Starting, 0, now);
        true
    }
    pub(super) fn advance_generation(&mut self) -> bool {
        let Some(next) = self.clock.advance() else {
            self.exhausted();
            return false;
        };
        self.generation = next;
        self.marker_sent = false;
        self.seen_status = None;
        true
    }
    pub(super) fn next_assessment(&mut self) -> Option<u64> {
        match self.clock.next() {
            Some(n) => Some(n),
            None => {
                self.exhausted();
                None
            }
        }
    }
    fn exhausted(&mut self) {
        self.fail(K::WorkerDisconnected, 0);
        if let Some(plan) = self.target.as_ref() {
            plan.io_gate.close();
            if let Some(ingress) = plan.ingress.as_ref() {
                ingress.invalidate_top_position();
            }
        }
        self.retire_active(true);
        self.finish_retirement();
    }
    pub(super) fn queue_marker(&mut self, kind: K, unknown: u64, now: u64) {
        let Some(plan) = self.target.clone() else {
            return;
        };
        let Some(seq) = self.next_assessment() else {
            return;
        };
        let observation =
            super::mapping::simple(&plan.settings, self.generation, seq, now, kind, unknown);
        self.prepare(observation, &plan.settings, Claim::Unbound);
        self.marker_sent = true;
    }
    pub(super) fn fail(&mut self, kind: K, unknown: u64) {
        if let Some(plan) = self.target.as_ref() {
            self.failure = Some(Failure {
                settings: plan.settings.clone(),
                epoch: plan.capture_epoch,
                kind,
                unknown,
            });
        }
        self.marker_sent = false;
    }
    pub(super) fn fail_unknown(&mut self) {
        if let Some(active) = self.active.as_ref() {
            active.custody.unknown();
        }
        self.fail(K::UnknownLineage, 1);
    }
}
