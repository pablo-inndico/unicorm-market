use super::super::*;
use crate::{OpenInterestRecordContext, RecordedInputContext, RecordedQualityApplication};
use v2_market_observation::{MetricSnapshot, OpenInterestApplyOutcome};

pub(super) fn policy(c: &Capture) -> OpenInterestPolicy {
    OpenInterestPolicy {
        freshness_us: c.settings.candidate().open_interest_freshness_us,
        max_join_skew_us: c.settings.candidate().max_cross_source_skew_us,
        metric_window_us: c.settings.candidate().open_interest_poll_us,
    }
}
fn sample(
    c: &Capture,
    route: SourceRoute,
    generation: u64,
    sequence: u64,
    at: u64,
) -> ProviderSampleIdentity {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        route,
        if route == SourceRoute::CurrentOpenInterest {
            IdentityProvenance::CompatibilityRoute
        } else {
            IdentityProvenance::PayloadVerified
        },
        generation,
        c.settings.revision(),
        c.settings.fingerprint(),
    );
    ProviderSampleIdentity::new(source, sequence, at, at).unwrap()
}
pub(super) fn mark(
    c: &Capture,
    generation: u64,
    sequence: u64,
    at: u64,
    price: f64,
) -> ObservationRecord {
    let observation = Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::ReferencePrice,
            sample(c, SourceRoute::MarkPrice, generation, sequence, at),
            [],
        ),
        ObservationPayload::ReferencePrice {
            mark_price: price,
            index_price: Some(price),
            estimated_settle_price: None,
            funding_rate: None,
            next_funding_time_us: None,
        },
    );
    ObservationRecord::from(observation).with_input_context(RecordedInputContext {
        recorded_at_us: at + 1,
        point: None,
        rpi: None,
        quality_application: None,
    })
}
pub(super) fn current(
    c: &Capture,
    owner: &mut OpenInterestReducer,
    n: u64,
    at: u64,
) -> ObservationRecord {
    let p = policy(c);
    let observation = Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::CurrentOpenInterest,
            sample(c, SourceRoute::CurrentOpenInterest, 3, n, at),
            [],
        ),
        ObservationPayload::CurrentOpenInterest {
            open_interest_base: 10.0 + n as f64,
            requested_cadence_us: p.metric_window_us,
            observed_cadence_us: None,
            rate_limited: false,
        },
    );
    let outcome = owner.apply(observation, at + 5);
    let snapshot = owner.snapshot();
    ObservationRecord::with_open_interest(
        observation,
        [snapshot.relative_change, snapshot.marked_quote_amount],
        OpenInterestRecordContext {
            outcome,
            freshness_us: p.freshness_us,
            max_join_skew_us: p.max_join_skew_us,
            metric_window_us: p.metric_window_us,
            relative_inputs: snapshot.relative_inputs,
            marked_inputs: snapshot.marked_inputs,
        },
    )
    .with_input_context(RecordedInputContext {
        recorded_at_us: at + 5,
        point: None,
        rpi: None,
        quality_application: None,
    })
}
pub(super) fn fixture(c: &Capture) -> (Vec<ObservationRecord>, OpenInterestReducer) {
    let mut owner = OpenInterestReducer::new(policy(c)).unwrap();
    let a = mark(c, 7, 41, 100, 100.0);
    let b = mark(c, 7, 1, 110, 200.0); // Provider sequences are not an actor-order clock.
    owner.apply(a.observation, 100);
    let first = current(c, &mut owner, 1, 120);
    owner.apply(b.observation, 130); // A buffered mark is consumed AFTER first current OI.
    let second = current(c, &mut owner, 2, 130);
    (vec![a, b, first, second], owner)
}
pub(super) fn quality(
    c: &Capture,
    at: u64,
    capacity: usize,
    applied: bool,
    recorded_at: u64,
) -> ObservationRecord {
    let p = policy(c);
    let identity = sample(c, SourceRoute::CurrentOpenInterest, 3, 0, at);
    let value = OpenInterestSourceQuality {
        family: ObservationFamily::CurrentOpenInterest,
        identity,
        samples: 0,
        requests: 0,
        rate_limits: 0,
        failures: 0,
        queue_capacity: capacity,
        queue_depth: 0,
        queue_high_water: 0,
        dropped_outputs: 0,
        backoff_us: 0,
        observed_cadence_us: None,
        request_latency: OpenInterestLatencyQuality::default(),
        availability: ObservationAvailability::Warming,
        limitations: LimitationSet::default(),
    };
    assert!(value.is_semantically_valid());
    ObservationRecord::with_open_interest(
        Observation::new(
            ObservationHeader::new(
                DataClass::QualityMetadata,
                ObservationFamily::CurrentOpenInterest,
                identity,
                [],
            ),
            ObservationPayload::OpenInterestSourceQuality(value),
        ),
        Box::<[MetricSnapshot]>::default(),
        OpenInterestRecordContext {
            outcome: OpenInterestApplyOutcome::Ignored,
            freshness_us: p.freshness_us,
            max_join_skew_us: p.max_join_skew_us,
            metric_window_us: p.metric_window_us,
            relative_inputs: None,
            marked_inputs: None,
        },
    )
    .with_input_context(RecordedInputContext {
        recorded_at_us: recorded_at,
        point: None,
        rpi: None,
        quality_application: Some(if applied {
            RecordedQualityApplication::Applied
        } else {
            RecordedQualityApplication::Refused
        }),
    })
}
pub(super) fn record(c: &Capture, row: ObservationRecord) {
    if let Some(context) = row.open_interest {
        assert_eq!(
            c.recorder
                .as_ref()
                .unwrap()
                .try_record_open_interest_with_input_context(
                    row.observation,
                    row.metrics,
                    *context,
                    c.settings.clone(),
                    row.input_context.map(|v| *v)
                ),
            ObservationAdmission::Accepted
        );
    } else {
        c.record(row);
    }
}

#[test]
fn reference_without_current_oi_has_no_unknown_terminal_valuation() {
    use crate::observation::{CausalOiReplay, HistoricalReplayAudit, replay_causal_oi};
    let c = Capture::new();
    let rows = [mark(&c, 7, 1, 100, 100.0)];
    let result = replay_causal_oi(
        &rows,
        HistoricalReplayAudit::default(),
        110,
        false,
        &c.settings,
    )
    .unwrap();
    assert!(matches!(
        result,
        CausalOiReplay::Verified {
            snapshot: None,
            terminal_known: true
        }
    ));
}
#[test]
fn a_first_recorded_reset_requires_the_missing_prior_current_prefix() {
    use crate::observation::{CausalOiReplay, HistoricalReplayAudit, replay_causal_oi};
    let c = Capture::new();
    let (mut rows, _) = fixture(&c);
    rows[2].open_interest.as_mut().unwrap().outcome = OpenInterestApplyOutcome::ResetGeneration;
    let result = replay_causal_oi(
        &rows,
        HistoricalReplayAudit::default(),
        135,
        false,
        &c.settings,
    )
    .unwrap();
    assert!(matches!(result, CausalOiReplay::MissingSelectedInput));
}
#[test]
fn a_stale_unrecorded_mark_is_unknown_instead_of_a_false_numerical_divergence() {
    use crate::observation::{CausalOiReplay, HistoricalReplayAudit, replay_causal_oi};
    let c = Capture::new();
    let mut owner = OpenInterestReducer::new(policy(&c)).unwrap();
    owner.apply(mark(&c, 7, 1, 100, 100.0).observation, 100);
    let at = 100 + policy(&c).freshness_us + 100;
    let row = current(&c, &mut owner, 1, at);
    assert_eq!(row.metrics[1].value, None);
    assert!(
        row.metrics[1]
            .limitations
            .contains(LimitationCode::StaleInput)
    );
    let result = replay_causal_oi(
        &[row],
        HistoricalReplayAudit::default(),
        at + 5,
        false,
        &c.settings,
    )
    .unwrap();
    assert!(matches!(result, CausalOiReplay::MissingSelectedInput));
}
