use super::*;
use crate::{RecordedInputContext, RecordedRpiContext, RecordedRpiOutcome, ReferenceRecordContext};
use v2_market_observation::{
    BasisContractType, ProviderBasisCandidate, ProviderBasisPeriod, ProviderBasisPolicy,
    ReferenceAdmission, ReferenceFactBatch, ReferenceObservationReducer, RpiReducerOutcome,
};

const P: u64 = 300_000_000;

pub(super) fn fact(
    c: &Capture,
    route: SourceRoute,
    n: u64,
    at: u64,
    payload: ObservationPayload,
) -> TypedObservation {
    let family = payload.family();
    let source = SourceIdentity::new(
        VenueId::Binance,
        if route == SourceRoute::SpotPublicTrade {
            MarketFamily::Spot
        } else {
            MarketFamily::UsdM
        },
        PairIdentity::new("BTCUSDT").unwrap(),
        route,
        IdentityProvenance::PayloadVerified,
        1,
        c.settings.revision(),
        c.settings.fingerprint(),
    );
    let class = if family == ObservationFamily::ExecutedTrade {
        DataClass::DirectMarketEvent
    } else {
        DataClass::ProviderAggregateSample
    };
    Observation::new(
        ObservationHeader::new(
            class,
            family,
            ProviderSampleIdentity::new(source, n, at, at).unwrap(),
            [],
        ),
        payload,
    )
}

fn admit(c: &Capture, row: ObservationRecord) {
    assert_eq!(
        c.recorder
            .as_ref()
            .unwrap()
            .try_record_with_input_context_lazy(
                row.observation,
                c.settings.clone(),
                row.reference.map(|v| *v),
                || row.input_context.map(|v| *v),
                || row.metrics,
            ),
        ObservationAdmission::Accepted
    );
}

pub(super) fn reference_and_trades(c: &Capture) -> TypedObservation {
    let stale = c.settings.candidate().stale_after_us;
    let skew = c.settings.candidate().max_cross_source_skew_us;
    let mut owner = ReferenceObservationReducer::new(
        c.settings.revision(),
        c.settings.fingerprint(),
        PairIdentity::new("BTCUSDT").unwrap(),
        v2_market_observation::DivergencePolicy::new(stale, skew).unwrap(),
        ProviderBasisPolicy::new(stale, skew).unwrap(),
    );
    let window = c.settings.operation_profile().policy.fast_window_us;
    let capacity = c
        .settings
        .candidate()
        .observation_policy
        .high_rate_queue_capacity
        * 32;
    let mut trades = RpiExecutedReducer::new(window, capacity).unwrap();
    let mut trade_ordinal = 0;
    let mut mark = None;
    let payloads = [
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
        (
            SourceRoute::MarkPrice,
            ObservationPayload::ReferencePrice {
                mark_price: 102.0,
                index_price: Some(100.0),
                estimated_settle_price: None,
                funding_rate: Some(0.0001),
                next_funding_time_us: Some(2 * P),
            },
        ),
        (
            SourceRoute::FundingPolicy,
            ObservationPayload::FundingPolicy {
                adjusted_rate_cap: 0.0075,
                adjusted_rate_floor: -0.0075,
                funding_interval_hours: 8,
            },
        ),
    ];
    for (i, (route, payload)) in payloads.into_iter().enumerate() {
        let at = 2 * P - 20 + i as u64;
        let input = fact(c, route, i as u64 + 1, at, payload);
        if route == SourceRoute::MarkPrice {
            mark = Some(input);
        }
        let admission = ReferenceAdmission::new(at, i as u64 + 1).unwrap();
        owner
            .accept_batch(
                &ReferenceFactBatch::from_observation(&input).unwrap(),
                admission,
            )
            .unwrap();
        let mut row = ObservationRecord::with_reference(
            input,
            ReferenceRecordContext::from_snapshot(admission, stale, skew, &owner.snapshot(at)),
        );
        let mut context = RecordedInputContext {
            recorded_at_us: at,
            point: None,
            rpi: None,
            quality_application: None,
        };
        if route == SourceRoute::FuturesPublicTrade {
            trade_ordinal += 1;
            assert_eq!(
                trades.apply(RpiExecutedTrade {
                    sequence: input.header.sample.provider_sequence,
                    receive_time_us: at,
                    total_quantity: 4.0,
                    non_rpi_quantity: Some(3.0)
                }),
                RpiReducerOutcome::Applied
            );
            let result = trades.snapshot();
            row.metrics = Box::new([result.quantity, result.share]);
            context.rpi = Some(RecordedRpiContext {
                window_us: window,
                capacity,
                application_ordinal: Some(trade_ordinal),
                quantity_formula: result.quantity.identity.formula,
                share_formula: result.share.identity.formula,
                outcome: RecordedRpiOutcome::Applied,
            });
        }
        admit(c, row.with_input_context(context));
    }
    provider(c, &mut owner, 6, 1, 2 * P - 5);
    let admission = ReferenceAdmission::new(2 * P, 7).unwrap();
    assert!(
        owner.accept_timer(2 * P, admission).unwrap(),
        "COHORT closed checkpoint"
    );
    let mut timer = fact(
        c,
        SourceRoute::ProviderBasis,
        0,
        2 * P,
        ObservationPayload::ReferenceCheckpoint { timer_us: 2 * P },
    );
    timer.header.data_class = DataClass::V2DerivedMetric;
    admit(
        c,
        ObservationRecord::with_reference(
            timer,
            ReferenceRecordContext::from_snapshot(admission, stale, skew, &owner.snapshot(2 * P)),
        ),
    );
    provider(c, &mut owner, 8, 2, 2 * P + skew + 20);
    mark.expect("COHORT exact recorded mark")
}

fn provider(
    c: &Capture,
    owner: &mut ReferenceObservationReducer,
    ordinal: u64,
    sequence: u64,
    at: u64,
) {
    let mut seed = fact(
        c,
        SourceRoute::ProviderBasis,
        sequence,
        at,
        ObservationPayload::ReferenceCheckpoint { timer_us: at },
    );
    seed.header.sample.event_time_us = P;
    let admission = ReferenceAdmission::new(at, ordinal).unwrap();
    let sample = owner
        .accept_provider_candidate(
            ProviderBasisCandidate {
                identity: seed.header.sample,
                contract_type: BasisContractType::Perpetual,
                period: ProviderBasisPeriod::FiveMinutes,
                period_start_us: P,
                index_price: 100.0,
                futures_price: 101.0,
                absolute_basis: 1.0,
                basis_rate: 0.01,
                annualized_basis_rate: None,
            },
            admission,
        )
        .unwrap();
    let input = Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::ProviderBasis,
            sample.identity,
            sample.limitations.iter(),
        ),
        ObservationPayload::ProviderBasis {
            contract_type: sample.contract_type,
            period: sample.period,
            period_start_us: sample.period_start_us,
            index_price: sample.index_price,
            futures_price: sample.futures_price,
            absolute_basis: sample.absolute_basis,
            basis_rate: sample.basis_rate,
            annualized_basis_rate: sample.annualized_basis_rate,
            provider_period_revision: sample.provider_period_revision,
            record_kind: sample.record_kind,
            is_new_value: sample.is_new_value,
            closed_at_confirmation: sample.closed_at_confirmation,
        },
    );
    admit(
        c,
        ObservationRecord::with_reference(
            input,
            ReferenceRecordContext::from_snapshot(
                admission,
                c.settings.candidate().stale_after_us,
                c.settings.candidate().max_cross_source_skew_us,
                &owner.snapshot(at),
            ),
        ),
    );
}
