use super::*;
use crate::observation::*;
use v2_market_observation::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

pub(super) struct Fixture {
    pub settings: SharedSettingsSnapshot,
    pub inputs: Inputs,
    pub observed: ObservationSnapshot,
}
impl Fixture {
    pub fn new() -> Self {
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        c.observation_policy.executed_trade_bridge = true;
        c.observation_policy.reference_price_bridge = true;
        c.observation_policy.current_open_interest_bridge = true;
        c.observation_policy.high_rate_queue_capacity = 1;
        let settings = SettingsPort::new().apply(c).unwrap();
        let mut f = Self {
            observed: ObservationSnapshot::empty(settings.revision(), settings.fingerprint(), 1000),
            inputs: Inputs {
                base_disposition: super::super::BaseReplayDisposition::VerifiedSchema3,
                id: BaseCaptureRunId::new("publication-proof").unwrap(),
                items: vec![],
                captures: ObservationFamily::ALL
                    .into_iter()
                    .map(|x| (x, ObservationFamilyCapture::default()))
                    .collect(),
                rpi_capture: crate::observation::rpi_depth::RpiDepthCapture {
                    base_capture_run_id: BaseCaptureRunId::new("publication-proof").unwrap(),
                    records: vec![],
                    losses: vec![],
                    lineage_overflow: 0,
                    segment_count: 0,
                    retention_truncated: false,
                },
                oi_recorded_order: vec![],
            },
            settings,
        };
        let policy = DivergencePolicy::new(
            f.settings.candidate().stale_after_us,
            f.settings.candidate().max_cross_source_skew_us,
        )
        .unwrap();
        let mut reference = ReferenceObservationReducer::new(
            f.settings.revision(),
            f.settings.fingerprint(),
            PairIdentity::new("BTCUSDT").unwrap(),
            policy,
            ProviderBasisPolicy::new(policy.stale_after_us, policy.max_cross_source_skew_us)
                .unwrap(),
        );
        let window = f.settings.operation_profile().policy.fast_window_us;
        let mut rpi = RpiExecutedReducer::new(window, 32).unwrap();
        for (i, (route, payload)) in [
            (
                SourceRoute::SpotPublicTrade,
                ObservationPayload::ExecutedTrade {
                    side: TradeSide::Buy,
                    price: 100.0,
                    total_quantity: 4.0,
                },
            ),
            (
                SourceRoute::FuturesPublicTrade,
                ObservationPayload::ExecutedTradeRpi {
                    side: TradeSide::Buy,
                    buyer_is_maker: false,
                    price: 101.0,
                    total_quantity: 4.0,
                    non_rpi_quantity: Some(3.0),
                },
            ),
            (SourceRoute::MarkPrice, Self::mark_payload(102.0)),
        ]
        .into_iter()
        .enumerate()
        {
            let observation = f.observation(route, 1, (i as u64 + 1) * 100, payload);
            let admission =
                ReferenceAdmission::new(observation.header.sample.receive_time_us, i as u64 + 1)
                    .unwrap();
            reference
                .accept_batch(
                    &ReferenceFactBatch::from_observation(&observation).unwrap(),
                    admission,
                )
                .unwrap();
            let mut row = ObservationRecord::with_reference(
                observation,
                ReferenceRecordContext::new(
                    admission,
                    policy.stale_after_us,
                    policy.max_cross_source_skew_us,
                ),
            );
            let mut context = RecordedInputContext {
                recorded_at_us: 600,
                point: None,
                rpi: None,
                quality_application: None,
            };
            if route == SourceRoute::FuturesPublicTrade {
                assert_eq!(
                    rpi.apply(RpiExecutedTrade {
                        sequence: 1,
                        receive_time_us: 200,
                        total_quantity: 4.0,
                        non_rpi_quantity: Some(3.0)
                    }),
                    RpiReducerOutcome::Applied
                );
                let s = rpi.snapshot();
                row.metrics = Box::new([s.quantity, s.share]);
                context.rpi = Some(RecordedRpiContext {
                    window_us: window,
                    capacity: 32,
                    application_ordinal: Some(1),
                    quantity_formula: s.quantity.identity.formula,
                    share_formula: s.share.identity.formula,
                    outcome: RecordedRpiOutcome::Applied,
                });
            }
            f.push(row.with_input_context(context));
        }
        f.observed.reference = Some(reference.snapshot(350));
        let mut oi = OpenInterestReducer::new(f.oi_policy()).unwrap();
        let mark = f.inputs.capture(ObservationFamily::ReferencePrice).records[0].observation;
        oi.apply(mark, 300);
        for (sequence, at, value) in [(1, 350, 10.0), (2, 400, 12.0)] {
            let observation = f.observation(
                SourceRoute::CurrentOpenInterest,
                sequence,
                at,
                ObservationPayload::CurrentOpenInterest {
                    open_interest_base: value,
                    requested_cadence_us: f.oi_policy().metric_window_us,
                    observed_cadence_us: None,
                    rate_limited: false,
                },
            );
            let outcome = oi.apply(observation, at + 10);
            let s = oi.snapshot();
            let p = f.oi_policy();
            f.push(
                ObservationRecord::with_open_interest(
                    observation,
                    [s.relative_change, s.marked_quote_amount],
                    OpenInterestRecordContext {
                        outcome,
                        freshness_us: p.freshness_us,
                        max_join_skew_us: p.max_join_skew_us,
                        metric_window_us: p.metric_window_us,
                        relative_inputs: s.relative_inputs,
                        marked_inputs: s.marked_inputs,
                    },
                )
                .with_input_context(RecordedInputContext {
                    recorded_at_us: 600,
                    point: None,
                    rpi: None,
                    quality_application: None,
                }),
            );
        }
        let later = f.observation(SourceRoute::MarkPrice, 2, 480, Self::mark_payload(103.0));
        oi.apply(later, 500);
        f.push(
            ObservationRecord::with_reference(
                later,
                ReferenceRecordContext::new(
                    ReferenceAdmission::new(480, 4).unwrap(),
                    policy.stale_after_us,
                    policy.max_cross_source_skew_us,
                ),
            )
            .with_input_context(RecordedInputContext {
                recorded_at_us: 600,
                point: None,
                rpi: None,
                quality_application: None,
            }),
        );
        f.observed.open_interest = Some(oi.snapshot());
        let s = rpi.snapshot();
        f.observed.metrics = Box::new([s.quantity, s.share]);
        f.observed.publication_qualification = Some(Box::new(PublicationQualificationSnapshot {
            schema_version: PUBLICATION_QUALIFICATION_SCHEMA,
            data_class: DataClass::QualityMetadata,
            reference: Some(ReferencePublicationQualification {
                basis: TradePublicationQualification {
                    current: true,
                    lost: false,
                },
                premium_current: true,
            }),
            open_interest: Some(OpenInterestPublicationQualification {
                relative_current: true,
                marked_current: true,
                quality_blocked: false,
            }),
            executed_trade: Some(RpiPublicationQualification {
                input: Some(
                    f.inputs.capture(ObservationFamily::ExecutedTrade).records[1]
                        .observation
                        .header
                        .sample,
                ),
                trade: TradePublicationQualification {
                    current: true,
                    lost: false,
                },
                owner_stale: [false; 2],
            }),
        }));
        f
    }
    pub fn oi_policy(&self) -> OpenInterestPolicy {
        OpenInterestPolicy {
            freshness_us: self.settings.candidate().open_interest_freshness_us,
            max_join_skew_us: self.settings.candidate().max_cross_source_skew_us,
            metric_window_us: self.settings.candidate().open_interest_poll_us,
        }
    }
    pub fn mark_payload(price: f64) -> ObservationPayload {
        ObservationPayload::ReferencePrice {
            mark_price: price,
            index_price: Some(100.0),
            estimated_settle_price: None,
            funding_rate: None,
            next_funding_time_us: None,
        }
    }
    pub fn observation(
        &self,
        route: SourceRoute,
        sequence: u64,
        at: u64,
        payload: ObservationPayload,
    ) -> TypedObservation {
        let source = SourceIdentity::new(
            VenueId::Binance,
            if route == SourceRoute::SpotPublicTrade {
                MarketFamily::Spot
            } else {
                MarketFamily::UsdM
            },
            PairIdentity::new("BTCUSDT").unwrap(),
            route,
            if route == SourceRoute::CurrentOpenInterest {
                IdentityProvenance::CompatibilityRoute
            } else {
                IdentityProvenance::PayloadVerified
            },
            7,
            self.settings.revision(),
            self.settings.fingerprint(),
        );
        Observation::new(
            ObservationHeader::new(
                payload.data_class(),
                payload.family(),
                ProviderSampleIdentity::new(source, sequence, at, at).unwrap(),
                [],
            ),
            payload,
        )
    }
    pub fn push(&mut self, row: ObservationRecord) {
        self.data_mut(row.observation.header.family)
            .records
            .push(row);
    }
    pub fn data_mut(&mut self, family: ObservationFamily) -> &mut ObservationFamilyCapture {
        &mut self
            .inputs
            .captures
            .iter_mut()
            .find(|(f, _)| *f == family)
            .unwrap()
            .1
    }
    pub fn run(&self) -> MarketPublicationReplay {
        replay(
            &self.inputs,
            &self.settings,
            Some(&MarketPublicationContext {
                observed: Arc::new(self.observed.clone()),
            }),
        )
    }
}
