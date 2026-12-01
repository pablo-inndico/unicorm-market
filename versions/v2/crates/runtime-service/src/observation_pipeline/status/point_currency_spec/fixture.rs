//! Test provider boundary uses the same validated factories as live handoff.
use crate::market_worker_open_interest::slot::{self, CurrentOiSourceBinding};
use crate::observation_pipeline::{
    ingress::ObservationIngress,
    mapper::{self, ObservationWorkItem},
    point_transport,
};
use v2_market_data_binance::{
    AdapterPairIdentity, FuturesMarketFamily, FuturesStreamRoute, MarkPriceCompanion,
    MarkPriceFrame,
};
use v2_market_observation::{ObservationPayload, TypedObservation};
use v2_runtime_core::{
    MarketEvent, OpenInterestSample, ReferencePriceEvent, SharedSettingsSnapshot, SourceIdentity,
    SourceVenue,
};

pub(in crate::observation_pipeline) fn source(
    settings: &SharedSettingsSnapshot,
    generation: u64,
) -> CurrentOiSourceBinding {
    slot::start_source(settings.clone(), || Ok(()), || Some(generation))
        .unwrap()
        .unwrap()
        .binding()
        .clone()
}
pub(in crate::observation_pipeline) fn bound_item(
    ingress: &ObservationIngress,
    settings: &SharedSettingsSnapshot,
    observation: TypedObservation,
) -> ObservationWorkItem {
    let sample = observation.header.sample;
    let source = SourceIdentity {
        venue: SourceVenue::FuturesPerpetual,
        instrument: settings.pair().as_str().into(),
        sequence: sample.provider_sequence,
        event_time_us: sample.event_time_us,
        receive_time_us: sample.receive_time_us,
        source_revision: settings.revision(),
        source_fingerprint: settings.fingerprint(),
    };
    match observation.payload {
        ObservationPayload::ReferencePrice {
            mark_price,
            index_price,
            estimated_settle_price,
            funding_rate,
            next_funding_time_us,
        } => {
            let event = MarketEvent::ReferencePrice(ReferencePriceEvent {
                source,
                mark_price,
                index_price,
                estimated_settle_price,
                funding_rate,
                next_funding_time_us,
            });
            let context = MarkPriceCompanion {
                market_family: FuturesMarketFamily::UsdM,
                route: FuturesStreamRoute::Market,
                pair: AdapterPairIdentity::new(settings.pair().as_str()).unwrap(),
                symbol: AdapterPairIdentity::new(settings.pair().as_str()).unwrap(),
                source_generation: sample.source.source_generation,
                source_revision: settings.revision(),
                source_fingerprint: settings.fingerprint(),
                frame: MarkPriceFrame::from_event(&event).unwrap(),
            };
            point_transport::mark_item(ingress, &event, context, settings).unwrap()
        }
        ObservationPayload::CurrentOpenInterest {
            open_interest_base,
            requested_cadence_us,
            observed_cadence_us,
            rate_limited,
        } => {
            let event = MarketEvent::OpenInterest(OpenInterestSample {
                source,
                open_interest_base,
                requested_cadence_us,
                observed_cadence_us,
                rate_limited,
            });
            point_transport::oi_item(
                ingress,
                &event,
                &self::source(settings, sample.source.source_generation),
                settings,
            )
            .unwrap()
        }
        _ => mapper::direct_work_item(observation, settings).unwrap(),
    }
}

use crate::observation_pipeline::{
    family_state::initial_families,
    ingress::{IngressOutcome, ObservationReceiver},
    linked_recorder_supervisor::LinkedRecorderState,
    open_interest_audit::{CaptureBindingAuthority, OpenInterestAuditIngress},
    open_interest_owner::OpenInterestOwner,
    open_interest_source::supervisor::OpenInterestHistorySupervisor,
    reference_owner::ReferenceOwner,
    status::{ObservationCache, ObservationCacheRead, ObservationSnapshotState, publish_snapshot},
};
use std::sync::{Arc, RwLock};
use v2_market_observation::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

pub(in crate::observation_pipeline) struct Harness {
    pub settings: SharedSettingsSnapshot,
    pub ingress: ObservationIngress,
    pub receiver: ObservationReceiver,
    pub reference: ReferenceOwner,
    pub oi: OpenInterestOwner,
    pub status: Arc<
        RwLock<
            Option<
                crate::observation_pipeline::open_interest_source::current_status::CurrentOiStatus,
            >,
        >,
    >,
    time: u64,
}
impl Harness {
    pub fn new() -> Self {
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        c.dataset_policy.enabled = false;
        c.observation_policy.companion_recording_enabled = false;
        c.observation_policy.reference_price_bridge = true;
        c.observation_policy.current_open_interest_bridge = true;
        c.observation_policy.reference_queue_capacity = 1;
        c.observation_policy.sampled_queue_capacity = 1;
        let settings = SettingsPort::new().apply(c).unwrap();
        let (ingress, receiver) = ObservationIngress::bounded(settings.clone());
        let (audit, _) = OpenInterestAuditIngress::bounded(4, CaptureBindingAuthority::default());
        let status = Arc::new(RwLock::new(None));
        let oi = OpenInterestOwner::new(
            &settings,
            status.clone(),
            Arc::new(OpenInterestHistorySupervisor::start().unwrap()),
            audit,
        );
        Self {
            reference: ReferenceOwner::new(&settings).unwrap(),
            oi,
            settings,
            ingress,
            receiver,
            status,
            time: crate::now_us() - 1_000,
        }
    }
    pub fn item(&self, mark: bool, epoch: u64, sequence: u64) -> ObservationWorkItem {
        let source = v2_market_observation::SourceIdentity::new(
            VenueId::Binance,
            MarketFamily::UsdM,
            PairIdentity::new(self.settings.pair().as_str()).unwrap(),
            if mark {
                SourceRoute::MarkPrice
            } else {
                SourceRoute::CurrentOpenInterest
            },
            IdentityProvenance::PayloadVerified,
            epoch,
            self.settings.revision(),
            self.settings.fingerprint(),
        );
        let sample = ProviderSampleIdentity::new(
            source,
            sequence,
            self.time + sequence,
            self.time + sequence,
        )
        .unwrap();
        let payload = if mark {
            ObservationPayload::ReferencePrice {
                mark_price: 100.0 + sequence as f64,
                index_price: Some(100.0),
                estimated_settle_price: None,
                funding_rate: None,
                next_funding_time_us: None,
            }
        } else {
            ObservationPayload::CurrentOpenInterest {
                open_interest_base: 10.0 + sequence as f64,
                requested_cadence_us: self.settings.candidate().open_interest_poll_us,
                observed_cadence_us: Some(1),
                rate_limited: false,
            }
        };
        bound_item(
            &self.ingress,
            &self.settings,
            Observation::new(
                ObservationHeader::new(payload.data_class(), payload.family(), sample, []),
                payload,
            ),
        )
    }
    pub fn receive(&mut self) {
        let item = self.receiver.try_next().expect("actual queued item");
        let now = crate::now_us();
        self.reference.apply_item(&item, now).unwrap();
        self.oi
            .apply(&item, now, None, LinkedRecorderState::RecordingDisabled);
    }
    pub fn send(&mut self, mark: bool, epoch: u64, sequence: u64) {
        assert_eq!(
            self.ingress.try_publish(self.item(mark, epoch, sequence)),
            IngressOutcome::Accepted
        );
        self.receive();
    }
    pub fn publish(&mut self) -> Arc<ObservationSnapshot> {
        let oi = self
            .oi
            .snapshot(None, LinkedRecorderState::RecordingDisabled);
        let cache = ObservationCache::new();
        let families = initial_families(&self.settings);
        assert!(publish_snapshot(
            &cache,
            &self.ingress,
            None,
            LinkedRecorderState::RecordingDisabled,
            &self.settings,
            ObservationSnapshotState {
                public_trades: None,
                reference_point_witness: Some(self.reference.point_witness()),
                oi_point_witness: Some(self.oi.point_witness()),
                reference_witness: Some(self.reference.trade_witness()),
                rpi_fact: None,
                top_position: None,
                top_account: None,
                families: &families,
                metrics: &[],
                reference: self.reference.snapshot(),
                open_interest: oi,
                liquidation: None,
                global_account: None,
                global_account_change: None
            }
        ));
        match cache.try_read() {
            ObservationCacheRead::Ready(Some(snapshot)) => snapshot,
            _ => panic!("publication failed"),
        }
    }
}

pub(in crate::observation_pipeline) fn quality_status(
    samples: u64,
    failures: u64,
    unavailable: bool,
) -> v2_market_data_binance::OpenInterestStatus {
    let count = (samples + failures).min(512) as usize;
    let latency = if count == 0 {
        v2_runtime_core::LatencyDistribution::default()
    } else {
        v2_runtime_core::LatencyDistribution {
            current_us: Some(1),
            count,
            capacity: 512,
            p50_us: Some(1),
            p95_us: Some(1),
            p99_us: Some(1),
            max_us: Some(1),
            readiness: v2_runtime_core::LatencyReadiness::Ready,
            rejected_samples: 0,
        }
    };
    v2_market_data_binance::OpenInterestStatus {
        samples,
        failures,
        channel_capacity: 16,
        channel_high_water: usize::from(samples > 0),
        last_sample_us: if samples > 0 { crate::now_us() } else { 0 },
        last_observed_cadence_us: if samples >= 2 { Some(1) } else { None },
        request_latency: latency,
        unavailable_reason: unavailable.then(|| "temporary source failure".into()),
        ..Default::default()
    }
}
