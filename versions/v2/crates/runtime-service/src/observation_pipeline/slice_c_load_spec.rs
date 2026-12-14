use super::*;

const MIB: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug)]
struct MemoryProbe {
    live_after_drain: usize,
    high_water: usize,
    accepted: u64,
}

#[test]
#[ignore = "release-only Slice-C production-path memory gate"]
fn slice_c_real_owner_and_recorder_stay_inside_family_and_combined_budgets() {
    let funding = run_probe(
        &[ObservationFamily::FundingPolicy],
        ObservationFamily::FundingPolicy,
    );
    let basis = run_probe(
        &[ObservationFamily::ProviderBasis],
        ObservationFamily::ProviderBasis,
    );
    let combined = run_probe(
        &[
            ObservationFamily::FundingPolicy,
            ObservationFamily::ProviderBasis,
        ],
        ObservationFamily::ProviderBasis,
    );

    for (name, probe) in [("funding", funding), ("basis", basis)] {
        assert!(
            probe.live_after_drain <= 4 * MIB,
            "{name} live growth {} bytes exceeds 4 MiB",
            probe.live_after_drain
        );
        assert!(
            probe.high_water <= 4 * MIB,
            "{name} high-water growth {} bytes exceeds 4 MiB",
            probe.high_water
        );
    }
    assert!(combined.live_after_drain <= 8 * MIB);
    assert!(combined.high_water <= 12 * MIB);
    println!(
        "ROADMAP_5E_SLICE_C_MEMORY=funding_live={};funding_high={};basis_live={};basis_high={};combined_live={};combined_high={};funding_accepted={};basis_accepted={};combined_accepted={}",
        funding.live_after_drain,
        funding.high_water,
        basis.live_after_drain,
        basis.high_water,
        combined.live_after_drain,
        combined.high_water,
        funding.accepted,
        basis.accepted,
        combined.accepted,
    );
}

fn run_probe(families: &[ObservationFamily], blocked_family: ObservationFamily) -> MemoryProbe {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.funding_policy_sampler_enabled =
        families.contains(&ObservationFamily::FundingPolicy);
    candidate.observation_policy.provider_basis_sampler_enabled =
        families.contains(&ObservationFamily::ProviderBasis);
    candidate.observation_policy.companion_recording_enabled = true;
    candidate.dataset_policy.segment_rows = 64;
    let settings = port.apply(candidate).expect("probe settings");
    let observation_root = unique_root("slice-c-memory");
    let (base_recorder, base_id, base_status, base_root) =
        base_capture_status(&settings, "slice-c-memory-base");
    let baseline = ALLOCATOR_LIVE_BYTES.load(Ordering::Relaxed);
    LOAD_HIGH_WATER_BYTES.store(baseline, Ordering::Relaxed);
    LOAD_ALLOCATION_CALLS.store(0, Ordering::Relaxed);
    LOAD_ALLOCATED_BYTES.store(0, Ordering::Relaxed);
    MEASURE_LOAD_ALLOCATIONS.store(true, Ordering::Release);
    let pipeline = ObservationPipeline::with_recording_root_and_status(
        observation_root.clone(),
        base_status.link(),
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while !pipeline.apply_settings(settings.clone()) {
        assert!(Instant::now() < deadline, "Slice-C pipeline did not apply");
        std::thread::yield_now();
    }
    let blocked =
        block_first_observation_segment(&observation_root, &settings, &base_id, blocked_family);

    let started = Instant::now();
    let mut accepted = [0_u64; ObservationFamily::ALL.len()];
    let mut sequence = [0_u64; ObservationFamily::ALL.len()];
    let receive_base = crate::now_us();
    for virtual_ms in 0_u64..60_000 {
        let due = if (30_000..31_000).contains(&virtual_ms) {
            virtual_ms % 100 == 0
        } else {
            virtual_ms % 1_000 == 0
        };
        if due {
            for family in families {
                let index = usize::from(family.code() - 1);
                sequence[index] += 1;
                let observation = slice_c_observation(
                    &settings,
                    *family,
                    sequence[index],
                    receive_base.saturating_add(virtual_ms * 1_000),
                );
                assert_eq!(
                    pipeline.try_publish_direct(observation, &settings),
                    IngressOutcome::Accepted,
                    "{family:?} runtime ingress rejected required load"
                );
                accepted[index] += 1;
            }
        }
        let scheduled = started + Duration::from_micros((virtual_ms + 1) * 75);
        while Instant::now() < scheduled {
            std::hint::spin_loop();
        }
    }
    let elapsed = started.elapsed();
    wait_for_probe(&pipeline, families, &accepted, true);
    for family in families {
        let index = usize::from(family.code() - 1);
        let service_rate = accepted[index] as f64 / elapsed.as_secs_f64();
        assert!(
            service_rate >= 13.0,
            "{family:?} served only {service_rate:.2}/s"
        );
    }
    let blocked_snapshot = probe_snapshot(&pipeline, blocked_family);
    assert_eq!(blocked_snapshot.telemetry.recorder_queue_capacity, 32);
    assert!(blocked_snapshot.telemetry.recorder_queue_high_water <= 32);
    assert!(blocked_snapshot.telemetry.recorder_queue_high_water > 0);
    assert!(blocked_snapshot.telemetry.recorder_drops > 0);
    release_blocked_observation_segment(blocked);

    for family in families {
        let index = usize::from(family.code() - 1);
        sequence[index] += 1;
        let observation = slice_c_observation(
            &settings,
            *family,
            sequence[index],
            receive_base.saturating_add(60_000_001),
        );
        assert_eq!(
            pipeline.try_publish_direct(observation, &settings),
            IngressOutcome::Accepted
        );
        accepted[index] += 1;
    }
    wait_for_probe(&pipeline, families, &accepted, false);
    let live_after_drain = ALLOCATOR_LIVE_BYTES
        .load(Ordering::Relaxed)
        .saturating_sub(baseline);
    let high_water = LOAD_HIGH_WATER_BYTES
        .load(Ordering::Relaxed)
        .saturating_sub(baseline);
    MEASURE_LOAD_ALLOCATIONS.store(false, Ordering::Release);
    let accepted_total = families
        .iter()
        .map(|family| accepted[usize::from(family.code() - 1)])
        .sum();

    drop(pipeline);
    wait_for_writer_leases_to_close(&observation_root);
    drop(base_recorder);
    fs::remove_dir_all(base_root).expect("base cleanup");
    fs::remove_dir_all(observation_root).expect("observation cleanup");
    MemoryProbe {
        live_after_drain,
        high_water,
        accepted: accepted_total,
    }
}

fn wait_for_probe(
    pipeline: &ObservationPipeline,
    families: &[ObservationFamily],
    accepted: &[u64; ObservationFamily::ALL.len()],
    expect_block: bool,
) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let ready = pipeline.snapshot().is_some_and(|snapshot| {
            families.iter().all(|family| {
                let state = snapshot
                    .families
                    .iter()
                    .find(|state| state.family == *family)
                    .expect("family snapshot");
                let index = usize::from(family.code() - 1);
                state.observed >= accepted[index]
                    && state.lost == 0
                    && (expect_block || state.telemetry.recorder_queue_depth == 0)
            })
        });
        if ready {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "Slice-C production path did not drain"
        );
        std::thread::yield_now();
    }
}

fn probe_snapshot(
    pipeline: &ObservationPipeline,
    family: ObservationFamily,
) -> v2_market_observation::FamilySnapshot {
    pipeline
        .snapshot()
        .expect("observation snapshot")
        .families
        .iter()
        .find(|state| state.family == family)
        .expect("family")
        .clone()
}

fn slice_c_observation(
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    family: ObservationFamily,
    sequence: u64,
    receive_time_us: u64,
) -> TypedObservation {
    let route = load_route(family);
    let source = ObservationSourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").expect("pair"),
        route,
        IdentityProvenance::PayloadVerified,
        1,
        settings.revision(),
        settings.fingerprint(),
    );
    let event_time_us = if family == ObservationFamily::ProviderBasis {
        600_000_000
    } else {
        receive_time_us.saturating_sub(1)
    };
    let sample = ProviderSampleIdentity::new(source, sequence, event_time_us, receive_time_us)
        .expect("sample");
    let payload = if family == ObservationFamily::FundingPolicy {
        ObservationPayload::FundingPolicy {
            adjusted_rate_cap: 0.0075,
            adjusted_rate_floor: -0.0075,
            funding_interval_hours: 8,
        }
    } else {
        ObservationPayload::ProviderBasis {
            contract_type: v2_market_observation::BasisContractType::Perpetual,
            period: ProviderBasisPeriod::FiveMinutes,
            period_start_us: 600_000_000,
            index_price: 60_000.0,
            futures_price: 60_030.0,
            absolute_basis: 30.0,
            basis_rate: 0.0005,
            annualized_basis_rate: Some(0.05256),
            provider_period_revision: None,
            record_kind: ProviderBasisRecordKind::OutsideRetentionAudit,
            is_new_value: false,
            closed_at_confirmation: false,
        }
    };
    Observation::new(
        ObservationHeader::new(DataClass::ProviderAggregateSample, family, sample, []),
        payload,
    )
}
