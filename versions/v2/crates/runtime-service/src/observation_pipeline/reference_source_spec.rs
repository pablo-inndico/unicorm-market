use v2_market_data_binance::{
    FundingPolicyDisposition, FundingPolicySample, ProviderBasisResponse,
};

use v2_market_observation::{
    DataClass, IdentityProvenance, MarketFamily, Observation, ObservationFamily, ObservationHeader,
    ObservationPayload, PairIdentity, ProviderBasisRecordKind, ProviderSampleIdentity,
    ReferenceSourceQuality, SampledSourceReason, SampledSourceState, SourceIdentity, SourceRoute,
    VenueId,
};
use v2_runtime_core::{SettingsCandidate, SettingsPort};

use super::{
    apply_family_state, initial_families, mapper,
    reference_owner::ReferenceOwner,
    reference_source::{
        self,
        plan::{ReferenceFamily, ReferencePlan},
    },
};

fn settings() -> v2_runtime_core::SharedSettingsSnapshot {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.funding_policy_sampler_enabled = true;
    candidate.observation_policy.provider_basis_sampler_enabled = true;
    SettingsPort::new().apply(candidate).expect("settings")
}

#[test]
fn consecutive_requests_keep_one_generation_and_produce_real_cadence() {
    let settings = settings();
    let mut families = initial_families(&settings);
    for (request_sequence, started, received) in [(1, 100, 110), (3, 200, 210)] {
        let observation = reference_source::funding_observation(
            FundingPolicyDisposition::Reported(FundingPolicySample {
                symbol: "BTCUSDT".to_owned(),
                adjusted_rate_cap: 0.0075,
                adjusted_rate_floor: -0.0075,
                funding_interval_hours: 8,
                request_started_us: started,
                received_at_us: received,
                source_revision: settings.revision(),
                source_fingerprint: settings.fingerprint(),
                sampler_generation: 1,
                request_sequence,
            }),
        )
        .expect("reported policy observation");
        let item = mapper::direct_work_item(observation, &settings).expect("valid work item");
        assert!(apply_family_state(&mut families, &item, &settings).is_some());
        if request_sequence == 1 {
            let quality =
                reference_source::funding_observation(FundingPolicyDisposition::NotReported {
                    symbol: "BTCUSDT".to_owned(),
                    request_started_us: 140,
                    received_at_us: 150,
                    source_revision: settings.revision(),
                    source_fingerprint: settings.fingerprint(),
                    sampler_generation: 1,
                    request_sequence: 2,
                })
                .expect("provider-not-reported quality");
            let item = mapper::direct_work_item(quality, &settings).expect("quality work item");
            assert!(apply_family_state(&mut families, &item, &settings).is_some());
            let family = &families[usize::from(ObservationFamily::FundingPolicy.code() - 1)];
            assert_eq!(family.last_sequence, 1);
            assert_eq!(family.last_receive_time_us, 110);
        }
    }

    let family = &families[usize::from(ObservationFamily::FundingPolicy.code() - 1)];
    assert_eq!(family.generation, 1);
    assert_eq!(family.last_sequence, 3);
    assert_eq!(family.observed, 2);
    assert_eq!(family.telemetry.observed_cadence_us, Some(100));
    assert_eq!(family.telemetry.recoveries, 0);
}

#[test]
fn newer_generation_quality_preserves_last_market_fact_and_blocks_cross_generation_cadence() {
    let settings = settings();
    let mut families = initial_families(&settings);
    let first = reference_source::funding_observation(FundingPolicyDisposition::Reported(
        FundingPolicySample {
            symbol: "BTCUSDT".to_owned(),
            adjusted_rate_cap: 0.0075,
            adjusted_rate_floor: -0.0075,
            funding_interval_hours: 8,
            request_started_us: 100,
            received_at_us: 110,
            source_revision: settings.revision(),
            source_fingerprint: settings.fingerprint(),
            sampler_generation: 1,
            request_sequence: 1,
        },
    ))
    .expect("first market fact");
    let first = mapper::direct_work_item(first, &settings).expect("first work item");
    assert!(apply_family_state(&mut families, &first, &settings).is_some());

    let quality = reference_source::funding_observation(FundingPolicyDisposition::NotReported {
        symbol: "BTCUSDT".to_owned(),
        request_started_us: 140,
        received_at_us: 150,
        source_revision: settings.revision(),
        source_fingerprint: settings.fingerprint(),
        sampler_generation: 2,
        request_sequence: 1,
    })
    .expect("new lifecycle quality");
    let quality = mapper::direct_work_item(quality, &settings).expect("quality work item");
    assert!(apply_family_state(&mut families, &quality, &settings).is_some());
    let family = &families[usize::from(ObservationFamily::FundingPolicy.code() - 1)];
    assert_eq!(family.generation, 2);
    assert_eq!(family.observed, 1);
    assert_eq!(family.last_sequence, 1);
    assert_eq!(family.last_receive_time_us, 110);
    assert_eq!(
        family
            .last_source
            .expect("last market source")
            .source_generation,
        1
    );

    let recovered = reference_source::funding_observation(FundingPolicyDisposition::Reported(
        FundingPolicySample {
            symbol: "BTCUSDT".to_owned(),
            adjusted_rate_cap: 0.0075,
            adjusted_rate_floor: -0.0075,
            funding_interval_hours: 8,
            request_started_us: 200,
            received_at_us: 210,
            source_revision: settings.revision(),
            source_fingerprint: settings.fingerprint(),
            sampler_generation: 2,
            request_sequence: 2,
        },
    ))
    .expect("recovered market fact");
    let recovered = mapper::direct_work_item(recovered, &settings).expect("recovered work item");
    assert!(apply_family_state(&mut families, &recovered, &settings).is_some());
    let family = &families[usize::from(ObservationFamily::FundingPolicy.code() - 1)];
    assert_eq!(family.observed, 1);
    assert_eq!(family.last_sequence, 2);
    assert_eq!(family.last_receive_time_us, 210);
    assert_eq!(family.telemetry.observed_cadence_us, None);
}

#[test]
fn malformed_quality_cannot_mutate_generic_or_reference_runtime_state() {
    let settings = settings();
    let reason = SampledSourceReason::RateLimited;
    let identity = ProviderSampleIdentity::new(
        SourceIdentity::new(
            VenueId::Binance,
            MarketFamily::UsdM,
            PairIdentity::new("BTCUSDT").expect("pair"),
            SourceRoute::ProviderBasis,
            IdentityProvenance::PayloadVerified,
            2,
            settings.revision(),
            settings.fingerprint(),
        ),
        1,
        100,
        110,
    )
    .expect("identity");
    let quality = ReferenceSourceQuality {
        family: ObservationFamily::FundingPolicy,
        identity,
        state: SampledSourceState::RateLimited,
        reason,
        requests: 1,
        provider_weight: 0,
        rate_limits: 1,
        queue_depth: 0,
        queue_high_water: 0,
        dropped_outputs: 0,
        backoff_us: 100,
        limitations: reason.limitations(),
    };
    let observation = Observation::new(
        ObservationHeader::new(
            DataClass::QualityMetadata,
            ObservationFamily::FundingPolicy,
            identity,
            quality.limitations.iter(),
        ),
        ObservationPayload::ReferenceSourceQuality(quality),
    );

    assert!(mapper::direct_work_item(observation, &settings).is_none());

    let mut families = initial_families(&settings);
    let before_families = families.clone();
    let item = mapper::ObservationWorkItem {
        point: Default::default(),
        observation,
        settings: settings.clone(),
        admitted_at_us: mapper::monotonic_now_us(),
        capture_binding: super::open_interest_audit::CaptureBinding::unbound(),
    };
    assert!(apply_family_state(&mut families, &item, &settings).is_none());
    assert_eq!(families, before_families);

    let mut owner = ReferenceOwner::new(&settings).expect("reference owner");
    let before_reference = owner.snapshot();
    assert!(owner.apply(observation, 111).is_err());
    assert_eq!(owner.snapshot(), before_reference);
}

#[test]
fn reference_source_activation_follows_the_applied_settings_snapshot() {
    let port = SettingsPort::new();
    let disabled = port
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .expect("disabled settings");
    let disabled = ReferencePlan::without_ingress(disabled);
    assert!(
        !disabled
            .transport_key(ReferenceFamily::FundingPolicy)
            .enabled
    );
    assert!(
        !disabled
            .transport_key(ReferenceFamily::ProviderBasis)
            .enabled
    );

    let enabled = settings();
    let enabled = ReferencePlan::without_ingress(enabled);
    assert!(
        enabled
            .transport_key(ReferenceFamily::FundingPolicy)
            .enabled
    );
    assert!(
        enabled
            .transport_key(ReferenceFamily::ProviderBasis)
            .enabled
    );
}

#[test]
fn sampled_dtos_keep_settings_provenance_and_provider_basis_is_normalized_by_owner() {
    let settings = settings();
    let funding = reference_source::funding_observation(FundingPolicyDisposition::Reported(
        FundingPolicySample {
            symbol: "BTCUSDT".to_owned(),
            adjusted_rate_cap: 0.0075,
            adjusted_rate_floor: -0.0075,
            funding_interval_hours: 8,
            request_started_us: 100,
            received_at_us: 110,
            source_revision: settings.revision(),
            source_fingerprint: settings.fingerprint(),
            sampler_generation: 1,
            request_sequence: 1,
        },
    ))
    .expect("funding observation");
    assert_eq!(funding.header.family, ObservationFamily::FundingPolicy);
    assert_eq!(
        funding.header.sample.source.settings_fingerprint,
        settings.fingerprint()
    );

    let start = 600_000_000;
    let basis = reference_source::basis_observation(ProviderBasisResponse {
        pair: "BTCUSDT".to_owned(),
        contract_type: "PERPETUAL".to_owned(),
        period: "5m".to_owned(),
        index_price: 60_000.0,
        futures_price: 60_030.0,
        absolute_basis: 30.0,
        basis_rate: 0.0005,
        annualized_basis_rate: Some(0.05256),
        period_start_us: start,
        request_started_us: start + 1,
        received_at_us: start + 300_000_000,
        source_revision: settings.revision(),
        source_fingerprint: settings.fingerprint(),
        sampler_generation: 1,
        request_sequence: 1,
    })
    .expect("basis observation");
    let mut owner = ReferenceOwner::new(&settings).expect("owner");
    let update = owner
        .apply(basis, start + 300_000_001)
        .expect("valid candidate")
        .expect("reference update");
    let ObservationPayload::ProviderBasis {
        provider_period_revision,
        record_kind,
        is_new_value,
        ..
    } = update.observation.payload
    else {
        panic!("provider basis payload");
    };
    assert_eq!(provider_period_revision, Some(1));
    assert_eq!(record_kind, ProviderBasisRecordKind::ValueRevision);
    assert!(is_new_value);
}

#[test]
fn missing_funding_policy_is_projected_as_quality_instead_of_disappearing() {
    let settings = settings();
    let projected = reference_source::funding_observation(FundingPolicyDisposition::NotReported {
        symbol: "BTCUSDT".to_owned(),
        request_started_us: 100,
        received_at_us: 110,
        source_revision: settings.revision(),
        source_fingerprint: settings.fingerprint(),
        sampler_generation: 1,
        request_sequence: 1,
    });

    let projected = projected.expect("provider-not-reported must not vanish");
    assert_eq!(
        projected.header.data_class,
        v2_market_observation::DataClass::QualityMetadata
    );
    let v2_market_observation::ObservationPayload::ReferenceSourceQuality(quality) =
        projected.payload
    else {
        panic!("not-reported must remain operational quality metadata");
    };
    assert_eq!(
        quality.reason,
        v2_market_observation::SampledSourceReason::ProviderNotReported
    );
    assert_eq!(quality.identity.provider_sequence, 1);
    let item = mapper::direct_work_item(projected, &settings).expect("quality work item");
    let mut families = initial_families(&settings);
    assert!(apply_family_state(&mut families, &item, &settings).is_some());
    let family = &families[usize::from(ObservationFamily::FundingPolicy.code() - 1)];
    assert_eq!(family.observed, 0, "quality is not a market observation");
    assert_eq!(family.last_sequence, 0);
    assert_eq!(family.last_receive_time_us, 0);
    assert!(family.last_source.is_none());
    assert_eq!(
        family.availability,
        v2_market_observation::ObservationAvailability::Unavailable
    );
}
