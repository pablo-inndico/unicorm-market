use super::*;
use crate::observation_pipeline::{
    ingress::{IngressOutcome, ObservationIngress, ObservationReceiver},
    open_interest_audit::{
        CaptureBindingAuthority, OpenInterestAuditIngress, OpenInterestAuditReceiver,
    },
    open_interest_source::supervisor::OpenInterestHistorySupervisor,
};
use std::sync::{Arc, RwLock};
use v2_runtime_core::{SettingsCandidate, SettingsPort, SharedSettingsSnapshot};

pub(super) struct Fixture {
    pub settings: SharedSettingsSnapshot,
    pub owner: OpenInterestOwner,
    ingress: ObservationIngress,
    receiver: ObservationReceiver,
    _audit_receiver: OpenInterestAuditReceiver,
}
impl Fixture {
    pub fn new() -> Self {
        let mut candidate = SettingsCandidate::minimal("BTCUSDT");
        candidate.observation_policy.current_open_interest_bridge = true;
        candidate.observation_policy.reference_price_bridge = true;
        let settings = SettingsPort::new().apply(candidate).unwrap();
        let (ingress, receiver) = ObservationIngress::bounded_linked(
            settings.clone(),
            None,
            CaptureBindingAuthority::default(),
        );
        let (audit, audit_receiver) =
            OpenInterestAuditIngress::bounded(16, CaptureBindingAuthority::default());
        let owner = OpenInterestOwner::new(
            &settings,
            Arc::new(RwLock::new(None)),
            Arc::new(OpenInterestHistorySupervisor::start().unwrap()),
            audit,
        );
        Self {
            settings,
            owner,
            ingress,
            receiver,
            _audit_receiver: audit_receiver,
        }
    }
    pub fn item(
        &self,
        mark: bool,
        generation: u64,
        sequence: u64,
        time: u64,
        value: f64,
    ) -> ObservationWorkItem {
        let source = SourceIdentity::new(
            VenueId::Binance,
            MarketFamily::UsdM,
            PairIdentity::new("BTCUSDT").unwrap(),
            if mark {
                SourceRoute::MarkPrice
            } else {
                SourceRoute::CurrentOpenInterest
            },
            IdentityProvenance::PayloadVerified,
            generation,
            self.settings.revision(),
            self.settings.fingerprint(),
        );
        let observation = Observation::new(
            ObservationHeader::new(
                DataClass::ProviderAggregateSample,
                if mark {
                    ObservationFamily::ReferencePrice
                } else {
                    ObservationFamily::CurrentOpenInterest
                },
                ProviderSampleIdentity::new(source, sequence, time, time).unwrap(),
                [],
            ),
            if mark {
                ObservationPayload::ReferencePrice {
                    mark_price: value,
                    index_price: Some(value),
                    estimated_settle_price: None,
                    funding_rate: None,
                    next_funding_time_us: None,
                }
            } else {
                ObservationPayload::CurrentOpenInterest {
                    open_interest_base: value,
                    requested_cadence_us: self.settings.candidate().open_interest_poll_us,
                    observed_cadence_us: None,
                    rate_limited: false,
                }
            },
        );
        crate::observation_pipeline::mapper::direct_work_item(observation, &self.settings).unwrap()
    }
    pub fn submit(&mut self, item: ObservationWorkItem) -> bool {
        assert_eq!(self.ingress.try_publish(item), IngressOutcome::Accepted);
        let item = self.receiver.try_next().expect("actual bounded receiver");
        self.apply_direct(&item)
    }
    pub fn apply_direct(&mut self, item: &ObservationWorkItem) -> bool {
        self.owner
            .apply(
                item,
                item.observation.header.sample.receive_time_us.max(100),
                None,
                LinkedRecorderState::RecordingDisabled,
            )
            .continue_pipeline
    }
    pub fn state(&self) -> super::super::continuation::OpenInterestShellState {
        super::super::continuation::OpenInterestShellState::try_from((
            &self.owner,
            &self.settings,
            self.owner.assessed_at_us.max(100),
        ))
        .unwrap()
    }
    pub fn restore(&mut self) {
        let state = self.state();
        let live = super::super::continuation::rebind::OpenInterestRebind {
            current_status: self.owner.current_status.clone(),
            history_supervisor: self.owner.history_supervisor.clone(),
            audit: self.owner.audit.clone(),
            clock: 0.into(),
        };
        self.owner = OpenInterestOwner::try_from((state, &self.settings, 100, live)).unwrap();
        // Cold controls have no admission frontier; stored OI state must defend itself.
        (self.ingress, self.receiver) = ObservationIngress::bounded_linked(
            self.settings.clone(),
            None,
            CaptureBindingAuthority::default(),
        );
    }
    pub fn seed(&mut self) {
        assert!(self.submit(self.item(false, 1, 1, 10, 2.0)));
        assert!(self.submit(self.item(true, 2, 10, 20, 100.0)));
        let snapshot = self.state().domain.snapshot;
        assert_eq!(snapshot.marked_quote_amount.value, Some(200.0));
        let inputs = snapshot.marked_inputs.unwrap();
        assert_eq!(inputs.current.source.source_generation, 1);
        assert_eq!(inputs.mark.unwrap().source.source_generation, 2);
    }
}
