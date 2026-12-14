use super::*;
use v2_market_observation::liquidation::*;

pub(super) struct Capture {
    pub settings: v2_runtime_core::SharedSettingsSnapshot,
    pub root: PathBuf,
    pub base: PathBuf,
    pub id: BaseCaptureRunId,
    pub recorder: Option<ObservationRecorderSet>,
    base_root: PathBuf,
}

impl Capture {
    pub fn new() -> Self {
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        let p = &mut c.observation_policy;
        p.executed_trade_bridge = true;
        p.reference_price_bridge = true;
        p.current_open_interest_bridge = true;
        p.historical_open_interest_sampler = true;
        p.forced_liquidation_bridge = true;
        p.rpi_depth_source = true;
        p.global_account_ratio_sampler = true;
        p.top_trader_account_ratio_sampler = true;
        p.top_trader_position_ratio_sampler = true;
        p.companion_recording_enabled = true;
        let settings = SettingsPort::new().apply(c).unwrap();
        let base_root = root("semantic-base");
        let root = root("semantic-companions");
        let (id, base) = complete_base_run(&base_root, &settings, 1);
        let recorder =
            ObservationRecorderSet::start(root.clone(), settings.clone(), id.clone(), 16, 4)
                .unwrap();
        Self {
            settings,
            root,
            base,
            id,
            recorder: Some(recorder),
            base_root,
        }
    }
    pub fn record(&self, row: crate::ObservationRecord) {
        let r = self.recorder.as_ref().unwrap();
        let s = self.settings.clone();
        let admission = if let Some(context) = row.liquidation {
            r.try_record_liquidation_lazy(row.observation, s, || *context)
        } else if let Some(context) = row.global_account_change {
            r.try_record_global_account_lazy(row.observation, s, || {
                Some((row.metrics[0], *context))
            })
        } else if let Some(context) = row.top_account_change {
            r.try_record_top_account_lazy(row.observation, s, || Some((row.metrics[0], *context)))
        } else if let Some(context) = row.top_position_change {
            r.try_record_top_position_lazy(row.observation, s, || Some((row.metrics[0], *context)))
        } else {
            r.try_record_with_context_lazy(
                row.observation,
                s,
                row.reference.as_deref().copied(),
                || row.metrics,
            )
        };
        assert_eq!(admission, ObservationAdmission::Accepted);
    }
    pub fn close(&mut self) {
        self.recorder.take().unwrap().close().unwrap();
    }
    pub fn replay(
        &self,
        request: Request,
    ) -> Result<crate::combined::SemanticCaptureReplay, crate::ObservationReplayError> {
        crate::combined::replay_capture(&self.base, &self.root, self.settings.clone(), request)
    }
    pub fn loss(&self, family: ObservationFamily, at: u64) {
        assert_eq!(
            self.recorder.as_ref().unwrap().try_record_loss(
                family,
                crate::ObservationLossLineage::legacy(1, 9, at - 1, at)
            ),
            ObservationAdmission::Accepted
        );
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        if let Some(r) = self.recorder.take() {
            let _ = r.close();
        }
        for p in [&self.base_root, &self.root] {
            let _ = fs::remove_dir_all(p);
        }
    }
}

pub(super) fn liquidation(c: &Capture) -> crate::ObservationRecord {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::ForcedLiquidation,
        IdentityProvenance::PayloadVerified,
        1,
        c.settings.revision(),
        c.settings.fingerprint(),
    );
    let h = ObservationHeader::new(
        DataClass::DirectMarketEvent,
        ObservationFamily::ForcedLiquidation,
        ProviderSampleIdentity::new(source, 0, 1_000, 1_000).unwrap(),
        [LimitationCode::PartialProviderCoverage],
    );
    let fact = LiquidationDetails {
        instrument: LiquidationInstrument::new("BTCUSDT").unwrap(),
        side: LiquidationOrderSide::Sell,
        status: LiquidationOrderStatus::Filled,
        quantity_unit: LiquidationQuantityUnit::BaseAsset,
        order_price: 999.0,
        average_price: 100.0,
        original_quantity: 7.0,
        last_filled_quantity: 1.0,
        filled_quantity: 2.0,
        trade_time_us: 999,
    };
    let capacity = (c
        .settings
        .candidate()
        .observation_policy
        .liquidation_queue_capacity
        * 256)
        .min(MAX_LIQUIDATION_SAMPLES);
    let mut owner = LiquidationReducer::new(
        c.settings.operation_profile().policy.fast_window_us,
        capacity,
    )
    .unwrap();
    owner.apply(fact, h);
    owner.advance(1_001);
    crate::ObservationRecord::with_liquidation(
        Observation::new(h, ObservationPayload::ForcedLiquidationDetails(fact)),
        crate::LiquidationRecordContext {
            ordinal: 1,
            pre_input_assessed_at_us: 0,
            refresh_at_us: 1_001,
            owner_generation: 1,
            quality: crate::LiquidationQualityInputs {
                read: crate::LiquidationQualityRead::Healthy,
                loss_generation: 0,
                loss_receive_time_us: 0,
                opaque_generation: 0,
                missing_input_at_us: 0,
                invalid_input_at_us: 0,
            },
            result: qualify_liquidation_view(owner.view(), &c.settings, LimitationSet::default()),
        },
    )
}

pub(super) fn reference(c: &Capture) -> crate::ObservationRecord {
    reference_with(c, "BTCUSDT", c.settings.candidate().stale_after_us)
}
pub(super) fn reference_with(c: &Capture, pair: &str, stale: u64) -> crate::ObservationRecord {
    let mut observation = observation(&c.settings, ObservationFamily::ReferencePrice, 1, 100);
    observation.header.sample.source.pair = PairIdentity::new(pair).unwrap();
    let skew = c.settings.candidate().max_cross_source_skew_us;
    let mut owner = v2_market_observation::ReferenceObservationReducer::new(
        c.settings.revision(),
        c.settings.fingerprint(),
        observation.header.sample.source.pair,
        v2_market_observation::DivergencePolicy::new(stale, skew).unwrap(),
        v2_market_observation::ProviderBasisPolicy::new(stale, skew).unwrap(),
    );
    let admission = v2_market_observation::ReferenceAdmission::new(110, 1).unwrap();
    owner
        .accept_batch(
            &v2_market_observation::ReferenceFactBatch::from_observation(&observation).unwrap(),
            admission,
        )
        .unwrap();
    crate::ObservationRecord::with_reference(
        observation,
        crate::ReferenceRecordContext::from_snapshot(admission, stale, skew, &owner.snapshot(110)),
    )
}

#[test]
fn open_interest_matches_standalone_without_requiring_a_reference_sample() {
    for mode in 0..3 {
        let mut c = Capture::new();
        let mut policy = OpenInterestPolicy {
            freshness_us: c.settings.candidate().open_interest_freshness_us,
            max_join_skew_us: c.settings.candidate().max_cross_source_skew_us,
            metric_window_us: c.settings.candidate().open_interest_poll_us,
        };
        policy.freshness_us += u64::from(mode == 1);
        let mut owner = OpenInterestReducer::new(policy).unwrap();
        let mut rows = Vec::new();
        for (sequence, at, value) in [(1, 1_005, 10.0), (2, 2_005, 20.0)] {
            let source = SourceIdentity::new(
                VenueId::Binance,
                MarketFamily::UsdM,
                PairIdentity::new(if mode == 2 { "ETHUSDT" } else { "BTCUSDT" }).unwrap(),
                SourceRoute::CurrentOpenInterest,
                IdentityProvenance::CompatibilityRoute,
                1,
                c.settings.revision(),
                c.settings.fingerprint(),
            );
            let fact = Observation::new(
                ObservationHeader::new(
                    DataClass::ProviderAggregateSample,
                    ObservationFamily::CurrentOpenInterest,
                    ProviderSampleIdentity::new(source, sequence, at - 5, at).unwrap(),
                    [LimitationCode::ProviderUnitNotExplicit],
                ),
                ObservationPayload::CurrentOpenInterest {
                    open_interest_base: value,
                    requested_cadence_us: policy.metric_window_us,
                    observed_cadence_us: Some(policy.metric_window_us),
                    rate_limited: false,
                },
            );
            let outcome = owner.apply(fact, at);
            let view = owner.snapshot();
            let context = OpenInterestRecordContext {
                outcome,
                freshness_us: policy.freshness_us,
                max_join_skew_us: policy.max_join_skew_us,
                metric_window_us: policy.metric_window_us,
                relative_inputs: view.relative_inputs,
                marked_inputs: view.marked_inputs,
            };
            let metrics = vec![view.relative_change, view.marked_quote_amount].into_boxed_slice();
            assert_eq!(
                c.recorder.as_ref().unwrap().try_record_open_interest(
                    fact,
                    metrics.clone(),
                    context,
                    c.settings.clone()
                ),
                ObservationAdmission::Accepted
            );
            rows.push(ObservationRecord::with_open_interest(
                fact, metrics, context,
            ));
        }
        c.close();
        let expected = crate::replay_open_interest_records(&rows).unwrap().unwrap();
        let result = c.replay(Request::default()).unwrap();
        if mode == 0 {
            assert_eq!(result.open_interest, O::Reconstructed(expected));
        } else {
            let O::Diverged(error) = result.open_interest else {
                panic!("foreign OI policy/pair was certified");
            };
            assert!(error.reason.contains("Settings"));
        }
        assert_eq!(result.reference, O::Absent);
        assert_eq!(result.assessed_at_us, 2_005);
    }
}

#[cfg(unix)]
#[path = "replay_benchmark.rs"]
mod replay_benchmark;
