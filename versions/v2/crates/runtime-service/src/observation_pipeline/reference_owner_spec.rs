use v2_market_dataset::{
    BaseCaptureRunId, ObservationAdmission, ObservationRecorderSet, read_observation_family,
    replay_reference_records,
};
use v2_market_observation::{
    BasisContractType, DataClass, IdentityProvenance, MarketFamily, Observation, ObservationFamily,
    ObservationHeader, ObservationPayload, PairIdentity, ProviderBasisCandidate,
    ProviderBasisPeriod, ProviderBasisRecordKind, ProviderSampleIdentity, SourceIdentity,
    SourceRoute, TradeSide, VenueId,
};
use v2_runtime_core::{SettingsCandidate, SettingsPort};

use super::{ObservationPipeline, ingress::IngressOutcome, reference_owner::ReferenceOwner};

fn settings() -> v2_runtime_core::SharedSettingsSnapshot {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.reference_price_bridge = true;
    port.apply(candidate).expect("valid settings")
}

#[test]
fn timer_checkpoint_crosses_recorder_reader_and_replay_without_a_later_market_row() {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.provider_basis_sampler_enabled = true;
    candidate.observation_policy.companion_recording_enabled = true;
    candidate.stale_after_us = 600_000_000;
    let settings = port.apply(candidate).expect("recording settings");
    let root = std::env::temp_dir().join(format!(
        "v2-reference-checkpoint-{}-{}",
        std::process::id(),
        crate::now_us()
    ));
    let base_id = BaseCaptureRunId::new("timer-checkpoint-e2e").expect("base id");
    let recorder =
        ObservationRecorderSet::start(root.clone(), settings.clone(), base_id.clone(), 64, 4)
            .expect("recorder");
    let mut owner = ReferenceOwner::new(&settings).expect("owner");
    let period_end_us = 900_000_000;
    let inputs = [
        (
            trade(
                &settings,
                MarketFamily::Spot,
                SourceRoute::SpotPublicTrade,
                1,
                period_end_us - 10,
                period_end_us - 3,
            ),
            period_end_us - 2,
        ),
        (
            trade(
                &settings,
                MarketFamily::UsdM,
                SourceRoute::FuturesPublicTrade,
                2,
                period_end_us - 9,
                period_end_us - 2,
            ),
            period_end_us - 1,
        ),
    ];
    for (observation, admitted_at_us) in inputs {
        let update = owner
            .apply(observation, admitted_at_us)
            .expect("valid input")
            .expect("reference update");
        assert_eq!(
            recorder.try_record_with_context_lazy(
                update.observation,
                settings.clone(),
                Some(update.context),
                || Box::new([]),
            ),
            ObservationAdmission::Accepted
        );
    }
    let checkpoint = owner
        .on_timer(period_end_us)
        .expect("valid timer")
        .expect("new checkpoint");
    assert!(matches!(
        checkpoint.observation.payload,
        ObservationPayload::ReferenceCheckpoint { timer_us } if timer_us == period_end_us
    ));
    assert_eq!(
        recorder.try_record_with_context_lazy(
            checkpoint.observation,
            settings.clone(),
            Some(checkpoint.context),
            || Box::new([]),
        ),
        ObservationAdmission::Accepted
    );
    recorder.close().expect("close recorder");

    let mut stored = read_observation_family(
        &root,
        &base_id,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::ExecutedTrade,
    )
    .expect("stored trades")
    .records;
    stored.extend(
        read_observation_family(
            &root,
            &base_id,
            settings.revision(),
            settings.fingerprint(),
            ObservationFamily::ProviderBasis,
        )
        .expect("stored checkpoint")
        .records,
    );
    assert_eq!(stored.len(), 3);
    let replayed = replay_reference_records(&stored)
        .expect("replay")
        .expect("reference snapshot");
    assert_eq!(replayed, checkpoint.snapshot);
    std::fs::remove_dir_all(root).expect("cleanup");
}

fn trade(
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    family: MarketFamily,
    route: SourceRoute,
    sequence: u64,
    event_time_us: u64,
    receive_time_us: u64,
) -> v2_market_observation::TypedObservation {
    let source = SourceIdentity::new(
        VenueId::Binance,
        family,
        PairIdentity::new("BTCUSDT").expect("pair"),
        route,
        IdentityProvenance::PayloadVerified,
        1,
        settings.revision(),
        settings.fingerprint(),
    );
    let sample = ProviderSampleIdentity::new(source, sequence, event_time_us, receive_time_us)
        .expect("sample");
    Observation::new(
        ObservationHeader::new(
            DataClass::DirectMarketEvent,
            ObservationFamily::ExecutedTrade,
            sample,
            [],
        ),
        ObservationPayload::ExecutedTrade {
            side: TradeSide::Buy,
            price: if family == MarketFamily::Spot {
                60_000.0
            } else {
                60_030.0
            },
            total_quantity: 1.0,
        },
    )
}

#[test]
fn reference_owner_assigns_one_monotonic_admission_and_context_per_reference_row() {
    let settings = settings();
    let mut owner = ReferenceOwner::new(&settings).expect("owner");
    let spot = trade(
        &settings,
        MarketFamily::Spot,
        SourceRoute::SpotPublicTrade,
        1,
        100,
        105,
    );
    let perpetual = trade(
        &settings,
        MarketFamily::UsdM,
        SourceRoute::FuturesPublicTrade,
        2,
        101,
        106,
    );

    let first = owner
        .apply(spot, 110)
        .expect("valid spot")
        .expect("reference row");
    let second = owner
        .apply(perpetual, 111)
        .expect("valid perpetual")
        .expect("reference row");

    assert_eq!(first.context.admission.admission_time_us, 110);
    assert_eq!(first.context.admission.admission_ordinal, 1);
    assert_eq!(second.context.admission.admission_time_us, 111);
    assert_eq!(second.context.admission.admission_ordinal, 2);
    assert_eq!(
        second.snapshot.latest_admission,
        Some(second.context.admission)
    );
    let basis = second
        .snapshot
        .spot_perpetual_basis
        .metric
        .value
        .expect("basis");
    assert!((basis - 5.0).abs() < 1e-9);
    assert_eq!(owner.snapshot(), Some(second.snapshot));
}

#[test]
fn non_reference_rows_do_not_consume_reference_admission_ordinals() {
    let settings = settings();
    let mut owner = ReferenceOwner::new(&settings).expect("owner");
    let mut unrelated = trade(
        &settings,
        MarketFamily::UsdM,
        SourceRoute::FuturesPublicTrade,
        1,
        100,
        105,
    );
    unrelated.header.family = ObservationFamily::CurrentOpenInterest;
    unrelated.header.data_class = DataClass::ProviderAggregateSample;
    unrelated.payload = ObservationPayload::CurrentOpenInterest {
        open_interest_base: 10.0,
        requested_cadence_us: 1_000_000,
        observed_cadence_us: None,
        rate_limited: false,
    };

    assert_eq!(owner.apply(unrelated, 110).expect("ignored"), None);
    let first = owner
        .apply(
            trade(
                &settings,
                MarketFamily::Spot,
                SourceRoute::SpotPublicTrade,
                2,
                120,
                121,
            ),
            122,
        )
        .expect("valid spot")
        .expect("reference row");
    assert_eq!(first.context.admission.admission_ordinal, 1);
}

#[test]
fn pipeline_publishes_the_reference_snapshot_without_blocking_operator_reads() {
    let settings = settings();
    let pipeline = ObservationPipeline::new();
    let apply_deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
    while !pipeline.apply_settings(settings.clone()) {
        assert!(
            std::time::Instant::now() < apply_deadline,
            "settings apply timeout"
        );
        std::thread::yield_now();
    }
    assert_eq!(
        pipeline.try_publish_direct(
            trade(
                &settings,
                MarketFamily::Spot,
                SourceRoute::SpotPublicTrade,
                1,
                100,
                105,
            ),
            &settings,
        ),
        IngressOutcome::Accepted
    );
    assert_eq!(
        pipeline.try_publish_direct(
            trade(
                &settings,
                MarketFamily::UsdM,
                SourceRoute::FuturesPublicTrade,
                2,
                101,
                106,
            ),
            &settings,
        ),
        IngressOutcome::Accepted
    );

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
    loop {
        if let Some(reference) = pipeline.snapshot().and_then(|snapshot| snapshot.reference)
            && reference.spot_trade.is_some()
            && reference.perpetual_trade.is_some()
        {
            assert_eq!(reference.settings_revision, settings.revision());
            assert_eq!(reference.settings_fingerprint, settings.fingerprint());
            assert_eq!(
                reference
                    .latest_admission
                    .expect("latest admission")
                    .admission_ordinal,
                2
            );
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "reference snapshot timeout"
        );
        std::thread::yield_now();
    }
}

#[test]
fn provider_candidate_is_normalized_before_persistence_and_equal_closure_keeps_revision() {
    let settings = settings();
    let mut owner = ReferenceOwner::new(&settings).expect("owner");
    let start = 600_000_000;
    let end = start + ProviderBasisPeriod::FiveMinutes.duration_us();
    let skew = settings.candidate().max_cross_source_skew_us;
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").expect("pair"),
        SourceRoute::ProviderBasis,
        IdentityProvenance::PayloadVerified,
        1,
        settings.revision(),
        settings.fingerprint(),
    );
    let candidate = |sequence, receive_time_us| ProviderBasisCandidate {
        identity: ProviderSampleIdentity::new(source, sequence, start, receive_time_us)
            .expect("identity"),
        contract_type: BasisContractType::Perpetual,
        period: ProviderBasisPeriod::FiveMinutes,
        period_start_us: start,
        index_price: 60_000.0,
        futures_price: 60_030.0,
        absolute_basis: 30.0,
        basis_rate: 0.0005,
        annualized_basis_rate: Some(0.05256),
    };

    let first = owner
        .apply_provider_candidate(candidate(1, end + skew - 1), end + skew - 1)
        .expect("provisional");
    let second = owner
        .apply_provider_candidate(candidate(2, end + skew), end + skew)
        .expect("confirmation");
    let ObservationPayload::ProviderBasis {
        provider_period_revision: first_revision,
        record_kind: first_kind,
        closed_at_confirmation: first_closed,
        ..
    } = first.observation.payload
    else {
        panic!("provider payload");
    };
    let ObservationPayload::ProviderBasis {
        provider_period_revision: second_revision,
        record_kind: second_kind,
        is_new_value,
        closed_at_confirmation: second_closed,
        ..
    } = second.observation.payload
    else {
        panic!("provider payload");
    };

    assert_eq!(first_revision, Some(1));
    assert_eq!(second_revision, Some(1));
    assert_eq!(first_kind, ProviderBasisRecordKind::ValueRevision);
    assert_eq!(second_kind, ProviderBasisRecordKind::SameValueConfirmation);
    assert!(!first_closed);
    assert!(second_closed);
    assert!(!is_new_value);
    assert_eq!(second.context.admission.admission_ordinal, 2);
}

#[test]
fn timer_checkpoint_is_immediately_persistable_and_published() {
    let settings = settings();
    let mut owner = ReferenceOwner::new(&settings).expect("owner");
    let end = 900_000_000;
    owner
        .apply(
            trade(
                &settings,
                MarketFamily::Spot,
                SourceRoute::SpotPublicTrade,
                1,
                end - 10,
                end - 8,
            ),
            end - 7,
        )
        .expect("spot")
        .expect("spot update");
    owner
        .apply(
            trade(
                &settings,
                MarketFamily::UsdM,
                SourceRoute::FuturesPublicTrade,
                2,
                end - 9,
                end - 6,
            ),
            end - 5,
        )
        .expect("perpetual")
        .expect("perpetual update");
    let update = owner
        .on_timer(end)
        .expect("timer")
        .expect("persistable timer update");
    assert!(matches!(
        update.observation.payload,
        ObservationPayload::ReferenceCheckpoint { timer_us } if timer_us == end
    ));
    assert_eq!(update.context.admission.admission_ordinal, 3);
    assert_eq!(update.snapshot.periods.retained_checkpoints, 1);
    assert!(update.context.boundary.is_some());
    assert_eq!(owner.snapshot(), Some(update.snapshot));
    assert_eq!(owner.on_timer(end).expect("duplicate timer"), None);
}
