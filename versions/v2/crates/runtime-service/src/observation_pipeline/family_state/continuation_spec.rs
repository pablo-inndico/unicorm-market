use super::{
    super::{apply_family_state, initial_families},
    *,
};
use crate::observation_pipeline::{
    mapper::ObservationWorkItem, open_interest_audit::CaptureBinding,
};
use v2_market_observation::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

fn settings() -> SharedSettingsSnapshot {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.funding_policy_sampler_enabled = true;
    SettingsPort::new().apply(c).unwrap()
}
fn input(
    s: &SharedSettingsSnapshot,
    generation: u64,
    sequence: u64,
    time: u64,
    quality: bool,
) -> ObservationWorkItem {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::FundingPolicy,
        IdentityProvenance::PayloadVerified,
        generation,
        s.revision(),
        s.fingerprint(),
    );
    let identity = ProviderSampleIdentity::new(source, sequence, time, time).unwrap();
    let payload = if quality {
        ObservationPayload::ReferenceSourceQuality(ReferenceSourceQuality {
            family: ObservationFamily::FundingPolicy,
            identity,
            state: SampledSourceState::Healthy,
            reason: SampledSourceReason::None,
            requests: 1,
            provider_weight: 0,
            rate_limits: 0,
            queue_depth: 0,
            queue_high_water: 0,
            dropped_outputs: 0,
            backoff_us: 0,
            limitations: LimitationSet::default(),
        })
    } else {
        ObservationPayload::FundingPolicy {
            adjusted_rate_cap: 0.1,
            adjusted_rate_floor: -0.1,
            funding_interval_hours: 8,
        }
    };
    ObservationWorkItem {
        point: Default::default(),
        observation: Observation::new(
            ObservationHeader::new(
                if quality {
                    DataClass::QualityMetadata
                } else {
                    DataClass::ProviderAggregateSample
                },
                ObservationFamily::FundingPolicy,
                identity,
                [],
            ),
            payload,
        ),
        settings: s.clone(),
        admitted_at_us: 0,
        capture_binding: CaptureBinding::unbound(),
    }
}
fn restore(f: &[FamilySnapshot], s: &SharedSettingsSnapshot, cut: u64) -> Vec<FamilySnapshot> {
    let state = FamilyContinuationState::try_from((f, s, cut)).unwrap();
    Vec::try_from(FamilyRestoreRequest {
        state,
        settings: s,
        cut,
    })
    .unwrap()
}
#[test]
fn newer_quality_generation_preserves_older_source_and_actual_next_market_reset() {
    let s = settings();
    let mut original = initial_families(&s);
    for item in [input(&s, 1, 1, 100, false), input(&s, 2, 1, 101, true)] {
        assert!(apply_family_state(&mut original, &item, &s).is_some());
    }
    let i = usize::from(ObservationFamily::FundingPolicy.code() - 1);
    assert_eq!(original[i].generation, 2);
    assert_eq!(original[i].last_source.unwrap().source_generation, 1);
    let mut b = restore(&original, &s, 200);
    let next = input(&s, 2, 2, 102, false);
    apply_family_state(&mut original, &next, &s);
    apply_family_state(&mut b, &next, &s);
    assert_eq!(
        b[i].observed, original[i].observed,
        "restored old source must enter the same cross-generation reset branch"
    );
    assert_eq!(b, original);
}

#[test]
fn all_raw_telemetry_and_stale_appended_limitation_order_survive_without_overlay() {
    let s = settings();
    let mut f = initial_families(&s);
    let mut first = input(&s, 1, 1, 100, false);
    first.observation.header.limitations =
        LimitationSet::from_codes([LimitationCode::AdmissionLoss, LimitationCode::RecorderLoss]);
    apply_family_state(&mut f, &first, &s);
    super::super::refresh_freshness(&mut f, 200, 1);
    let i = usize::from(ObservationFamily::FundingPolicy.code() - 1);
    assert_eq!(
        &*f[i].limitations,
        &[
            LimitationCode::AdmissionLoss,
            LimitationCode::RecorderLoss,
            LimitationCode::StaleInput
        ]
    );
    f[i].telemetry = FamilyRuntimeTelemetry {
        queue_capacity: 11,
        queue_depth: 12,
        queue_high_water: 13,
        loss_boundaries: 14,
        lineage_overflow: u64::MAX,
        coalesced: 16,
        freshness_us: 17,
        observed_cadence_us: Some(0),
        recoveries: 19,
        queue_age_us: 20,
        queue_age_max_us: 21,
        processing_latency_us: 22,
        processing_latency_max_us: 23,
        fair_service_turns: 24,
        recorder_queue_capacity: 25,
        recorder_queue_depth: 26,
        recorder_queue_high_water: 27,
        recorder_drops: 28,
        recorder_segments: 29,
        recorder_records: 30,
        recorder_available: true,
    };
    f[i].lost = u64::MAX;
    f[i].observed = u64::MAX;
    f[0].coverage = Some(FamilyCoverage {
        retained_samples: 3,
        complete_samples: 2,
    });
    assert_eq!(
        restore(&f, &s, 300),
        f,
        "restore copies raw rows, not publication-derived telemetry"
    );
}

#[test]
fn generation_zero_source_present_zero_sequence_time_and_backward_or_equal_admission_remain_legal()
{
    let s = settings();
    let mut f = initial_families(&s);
    apply_family_state(&mut f, &input(&s, 0, 0, 0, false), &s);
    assert_eq!(restore(&f, &s, 100), f);
    for item in [
        input(&s, 1, 10, 100, false),
        input(&s, 1, 0, 90, false),
        input(&s, 1, 0, 90, false),
    ] {
        let mut b = restore(&f, &s, 100);
        assert_eq!(
            apply_family_state(&mut f, &item, &s),
            apply_family_state(&mut b, &item, &s)
        );
        assert_eq!(f, b);
    }
    let i = usize::from(ObservationFamily::FundingPolicy.code() - 1);
    assert_eq!(f[i].telemetry.observed_cadence_us, Some(0));
}

#[test]
fn saturating_quality_max_and_existing_plain_add_ordinary_profile_semantics_are_distinct() {
    let s = settings();
    let mut f = initial_families(&s);
    apply_family_state(&mut f, &input(&s, 1, 1, 100, false), &s);
    let i = usize::from(ObservationFamily::FundingPolicy.code() - 1);
    f[i].telemetry.recoveries = u64::MAX;
    assert!(apply_family_state(&mut f, &input(&s, 2, 2, 101, true), &s).is_some());
    assert_eq!(f[i].telemetry.recoveries, u64::MAX);
    let mut b = restore(&f, &s, 200);
    assert_eq!(b, f);
    let next = input(&s, 3, 3, 102, false);
    let a = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        apply_family_state(&mut f, &next, &s)
    }));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        apply_family_state(&mut b, &next, &s)
    }));
    // Frozen Cargo profiles: debug plain addition panics; release wraps. Neither is saturation.
    assert_eq!(a.is_err(), cfg!(debug_assertions));
    assert_eq!(result.is_err(), a.is_err());
    assert_eq!(f, b);
    if !cfg!(debug_assertions) {
        assert_eq!(f[i].telemetry.recoveries, 0);
    }
}

#[test]
fn malformed_family_order_scope_cut_coverage_and_ordered_limit_shape_fail_closed() {
    let s = settings();
    let f = initial_families(&s);
    let good = FamilyContinuationState::try_from((f.as_slice(), &s, 100)).unwrap();
    type Mutate = fn(&mut FamilyContinuationState);
    for mutate in [
        |x: &mut FamilyContinuationState| x.schema_version += 1,
        |x| x.rows.swap(0, 1),
        |x| x.rows[0].last_receive_time_us = 101,
        |x| {
            x.rows[0].coverage = Some(FamilyCoverage {
                retained_samples: 1,
                complete_samples: 2,
            })
        },
        |x| {
            x.rows[0].coverage = Some(FamilyCoverage {
                retained_samples: usize::MAX,
                complete_samples: 0,
            })
        },
        |x| x.rows[0].limitations_len = 65,
        |x| x.rows[0].limitations[1] = Some(LimitationCode::StaleInput),
        |x| {
            x.rows[0].limitations_len = 2;
            x.rows[0].limitations[0] = Some(LimitationCode::StaleInput);
            x.rows[0].limitations[1] = Some(LimitationCode::StaleInput);
        },
    ] as [Mutate; 8]
    {
        let mut bad = good.clone();
        mutate(&mut bad);
        assert!(
            Vec::<FamilySnapshot>::try_from(FamilyRestoreRequest {
                state: bad,
                settings: &s,
                cut: 100
            })
            .is_err()
        );
    }
    let mut actual = initial_families(&s);
    apply_family_state(&mut actual, &input(&s, 1, 1, 10, false), &s);
    let mut bad = FamilyContinuationState::try_from((actual.as_slice(), &s, 100)).unwrap();
    let i = usize::from(ObservationFamily::FundingPolicy.code() - 1);
    bad.rows[i]
        .last_source
        .as_mut()
        .unwrap()
        .settings_fingerprint ^= 1;
    assert!(
        Vec::<FamilySnapshot>::try_from(FamilyRestoreRequest {
            state: bad,
            settings: &s,
            cut: 100
        })
        .is_err()
    );
    assert!(FamilyContinuationState::try_from((&f[..11], &s, 100)).is_err());
    let mut too_many = f.clone();
    too_many[0].limitations = vec![LimitationCode::StaleInput; 65].into_boxed_slice();
    assert!(FamilyContinuationState::try_from((too_many.as_slice(), &s, 100)).is_err());
    let mut c = s.candidate().clone();
    c.observation_policy.reference_queue_capacity += 1;
    let changed = SettingsPort::new().apply(c).unwrap();
    assert!(
        Vec::<FamilySnapshot>::try_from(FamilyRestoreRequest {
            state: good,
            settings: &changed,
            cut: 100
        })
        .is_err()
    );
}

#[test]
fn fixed_family_state_retains_same_complete_settings_handle() {
    assert!(std::mem::size_of::<FamilyContinuationState>() < 16384);
    let s = settings();
    let f = initial_families(&s);
    let saved = FamilyContinuationState::try_from((f.as_slice(), &s, 100)).unwrap();
    assert!(std::sync::Arc::ptr_eq(&saved.settings, &s));
    assert_eq!(
        Vec::<FamilySnapshot>::try_from(FamilyRestoreRequest {
            state: saved,
            settings: &s,
            cut: 100
        })
        .unwrap(),
        f
    );
}
