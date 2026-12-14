//! Rejected process capability cannot regain authority through a lifecycle change.
use super::*;
impl Controller {
    pub(super) fn service_access_block(&mut self, now: u64, observe: &mut impl FnMut()) -> bool {
        if !self.access.blocked() {
            return false;
        }
        if matches!(
            self.pending,
            Some(Pending::Ready {
                claim: Claim::Notice {
                    outcome: CustodyOutcome::Failed(
                        _,
                        TopTraderPositionRequestFailure::AccessRejected { .. }
                    ),
                    ..
                },
                ..
            })
        ) {
            self.flush(now, observe);
            return true;
        }
        // Deliver the original normalized receipt only to its own Settings authority.
        if self.pending.is_none() {
            if let (Some(active), Some(plan), Some(origin)) = (
                self.active.as_ref(),
                self.target.as_ref(),
                self.access.snapshot().1,
            ) {
                if let Ok(Some(notice)) = active.custody.peek_notice() {
                    if matches!(
                        notice.outcome,
                        CustodyOutcome::Failed(
                            _,
                            TopTraderPositionRequestFailure::AccessRejected { .. }
                        )
                    ) && Arc::ptr_eq(&notice.settings, &plan.settings)
                        && origin.header.sample.source.settings_revision
                            == notice.request.source_revision
                        && origin.details.request_sequence == Some(notice.request.request_sequence)
                    {
                        let observation = v2_market_observation::Observation::new(
                            origin.header,
                            v2_market_observation::ObservationPayload::TopTraderPositionQuality(
                                origin.details,
                            ),
                        );
                        self.prepare(
                            Some(observation),
                            &notice.settings,
                            Claim::Notice {
                                request: notice.request,
                                outcome: notice.outcome,
                            },
                        );
                        self.flush(now, observe);
                        return true;
                    }
                }
            }
        }
        if self.active.is_some() {
            self.marker_sent = false;
        }
        if !self.retire_active(false) || !self.finish_retirement() {
            return true;
        }
        if self.access.has_pending() {
            return true;
        }
        if !self.marker_sent {
            let missing = self.access.snapshot().1.is_none();
            self.queue_marker(
                if missing {
                    K::UnknownLineage
                } else {
                    K::Stopped
                },
                if missing {
                    self.ledger.summary().unknown_incidents.max(1)
                } else {
                    0
                },
                now,
            );
            self.flush(now, observe);
        }
        true
    }
}
