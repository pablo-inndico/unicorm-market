//! Seven bounded cases share one real pipeline and differ only in credential faults.
use super::{
    Case, ObservationPipeline, checks, f1, inputs,
    kernel::Kernel,
    ownership::{self, until},
    recording, reference, rpi,
};
use crate::observation_pipeline::{
    rpi_depth_recorder::RpiDepthRecorderContext, rpi_depth_supervisor::RpiDepthSupervisor,
    top_account_source as f2, top_position_source as f3,
};
use std::sync::Arc;
use v2_market_data_binance::positioning::{
    TopTraderAccountCustodyError as E2, TopTraderPositionCustodyError as E3,
};
use v2_runtime_core::{
    BookDepth, DatasetPolicy, ObservationPolicy, SettingsCandidate, SettingsPort,
};

pub(super) fn exercise(case: Case, profile: &super::Profile) {
    let root = ownership::root();
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.book_depth = BookDepth::L20;
    candidate.stale_after_us = 30_000_000;
    candidate.dataset_policy = DatasetPolicy {
        enabled: true,
        queue_capacity: 32,
        segment_rows: 8,
        retention_segments: 64,
    };
    let policy = &mut candidate.observation_policy;
    policy.companion_recording_enabled = true;
    policy.operator_appendix_enabled = true;
    policy.global_account_ratio_sampler = true;
    policy.top_trader_account_ratio_sampler = true;
    policy.top_trader_position_ratio_sampler = true;
    policy.executed_trade_bridge = true;
    policy.reference_price_bridge = true;
    policy.current_open_interest_bridge = true;
    policy.forced_liquidation_bridge = true;
    policy.funding_policy_sampler_enabled = true;
    policy.provider_basis_sampler_enabled = true;
    policy.rpi_depth_source = true;
    policy.sampled_queue_capacity = 32;
    policy.high_rate_queue_capacity = 32;
    policy.depth_queue_capacity = 32;
    policy.reference_queue_capacity = 32;
    policy.liquidation_queue_capacity = 32;
    policy.loss_lineage_capacity = 4;
    let settings = port.apply(candidate).unwrap();
    let mut kernel = Kernel::new(port.clone(), settings.clone(), &root);
    let f1 = f1::Factory::new(settings.clone());
    let reference = reference::Factory::new(settings.clone());
    let rpi = rpi::Factory::new(settings.clone());
    let f2 = f2::fixture::FakeFactory::default();
    let f3 = f3::fixture::FakeFactory::default();
    let factory2: Arc<dyn f2::factory::TopSamplerFactory> = if case.missing_f2() {
        Arc::new(f2::factory::BinanceTopFactory::default())
    } else {
        Arc::new(f2.clone())
    };
    let factory3: Arc<dyn f3::factory::TopSamplerFactory> = if case.missing_f3() {
        Arc::new(f3::factory::BinanceTopFactory::default())
    } else {
        Arc::new(f3.clone())
    };
    let status = kernel.evidence.recorder_status_handle();
    let mut pipeline = ObservationPipeline::configured(
        root.join("companion"),
        Some(kernel.evidence.capture_link()),
        Arc::new(reference.clone()),
        Arc::new(f1.clone()),
        factory2,
        factory3,
    );
    // Cold replacement only: neither supervisor has received a plan or opened I/O.
    let cold = std::mem::replace(
        &mut pipeline.rpi_supervisor,
        Arc::new(RpiDepthSupervisor::start_linked(
            Arc::new(rpi.clone()),
            RpiDepthRecorderContext::linked(root.join("companion"), Some(status.clone())),
        )),
    );
    assert_eq!(cold.stop().orphan_workers, 0);
    drop(cold);
    kernel.accept(&pipeline, inputs::snapshot(crate::now_us()));
    kernel.accept(&pipeline, inputs::delta(crate::now_us(), 101));
    kernel.accept(&pipeline, inputs::bootstrap_trade(crate::now_us()));
    until(
        "base recorder established by production evidence path",
        || !status.read().unwrap().capture_run_id.is_empty(),
    );
    let capture = status.read().unwrap().capture_run_id.clone();
    // Install with capture OFF; ordinary activation alone does not imply that
    // each admission can already bind the linked companion capture.
    until(
        "linked recorders ready before counted facts or credential quality",
        || {
            kernel.plan(&pipeline)
                && pipeline.ordinary_ready_for_test(&settings)
                && f1::recorders_ready(&pipeline)
        },
    );
    kernel.state.lock().unwrap().market_enabled = true;
    until("full observation plan and healthy source factories", || {
        kernel.plan(&pipeline)
            && pipeline.ordinary_ready_for_test(&settings)
            && f1.starts() == 1
            && reference.started()
            && rpi.started()
            && (case.missing_f2() || f2.counters().0 == 1)
            && (case.missing_f3() || f3.counters().0 == 1)
    });
    let receipts = ownership::Receipts::retain(&pipeline);
    if !case.missing_f2() {
        assert!(f2.shares_settings(&settings));
    }
    if !case.missing_f3() {
        assert!(f3.shares_settings(&settings));
    }
    pipeline.advance_current_open_interest_generation();
    let period_end = crate::now_us() - 10_000;
    let mut sampled_times = Vec::with_capacity(3);
    for (end, ratio) in [(period_end - 300_000_000, 1.0), (period_end, 4.0)] {
        let now = crate::now_us();
        sampled_times.push(now);
        until("F1 request admitted", || f1.emit(now, end, ratio));
        if !case.missing_f2() {
            f1::admit(&kernel, &pipeline, E2::Unavailable, || {
                f2.emit_period(now, end, ratio)
            });
        }
        if !case.missing_f3() {
            f1::admit(&kernel, &pipeline, E3::Unavailable, || {
                f3.emit_period(now, end, ratio)
            });
        }
        live(&kernel, &pipeline, "sampled seed consumed", || {
            checks::sample_counts(&pipeline, case, sampled_times.len() as u64, false)
        });
    }
    let phase1 = public_phase(&mut kernel, &pipeline, &reference, &rpi, 1);
    if case.rejected_f2() {
        f2.reject_access();
    }
    if case.rejected_f3() {
        f3.reject_access();
    }
    live(
        &kernel,
        &pipeline,
        "intended credential fault is observable",
        || checks::fault_visible(&pipeline, case),
    );
    let fault_observed_us = crate::now_us();
    let now = crate::now_us();
    sampled_times.push(now);
    until("fresh post-fault F1 request admitted", || {
        f1.emit(now, period_end, 5.0)
    });
    if !case.missing_f2() && !case.rejected_f2() {
        f1::admit(&kernel, &pipeline, E2::Unavailable, || {
            f2.emit_period(now, period_end, 5.0)
        });
    }
    if !case.missing_f3() && !case.rejected_f3() {
        f1::admit(&kernel, &pipeline, E3::Unavailable, || {
            f3.emit_period(now, period_end, 5.0)
        });
    }
    live(
        &kernel,
        &pipeline,
        "post-fault sampled facts consumed",
        || checks::sample_counts(&pipeline, case, 3, true),
    );
    let phase2 = public_phase(&mut kernel, &pipeline, &reference, &rpi, 2);
    let snapshot = checks::complete(
        &kernel,
        &pipeline,
        case,
        fault_observed_us,
        phase2,
        period_end,
    );
    let operator = kernel.publish(&pipeline);
    profile.checkpoint();
    let proof = super::kernel::proof(
        case,
        &settings,
        &capture,
        &kernel.expected,
        &snapshot,
        &operator,
        [phase1, phase2],
        &sampled_times,
        period_end,
        fault_observed_us,
    );
    std::fs::write(
        root.join("operator-wire.txt"),
        v2_runtime_core::encode_operator_snapshot(&operator),
    )
    .unwrap();
    ownership::verify_wire(&root, &proof);
    // Observe source facade joins and owner/child receipts separately. Legacy
    // evidence/projection workers are process-owned, never claimed native-joined.
    pipeline.observe_capture(false);
    assert!(pipeline.positioning_supervisor.stop_complete_for_test());
    assert!(pipeline.top_account_supervisor.stop_complete_for_test());
    assert!(pipeline.top_position_supervisor.stop_complete_for_test());
    assert_eq!(pipeline.reference_supervisor.stop().orphan_lanes, 0);
    assert_eq!(pipeline.rpi_supervisor.stop().orphan_workers, 0);
    assert_eq!((f1.starts(), f1.stops()), (1, 1));
    assert!(reference.closed() && rpi.closed());
    for (missing, counters) in [
        (case.missing_f2(), f2.counters()),
        (case.missing_f3(), f3.counters()),
    ] {
        assert_eq!(
            (counters.0, counters.1),
            if missing { (0, 0) } else { (1, 1) }
        );
    }
    let mut disabled = settings.candidate().clone();
    disabled.observation_policy = ObservationPolicy::disabled();
    let stopped = port.apply(disabled).unwrap();
    until("ordinary owner retirement", || {
        pipeline.apply_settings(stopped.clone())
    });
    drop(pipeline);
    receipts.verify();
    drop(kernel);
    recording::wait_complete(&root, &capture);
    std::fs::write(
        root.join("scenario-proof.json"),
        serde_json::to_vec(&proof).unwrap(),
    )
    .unwrap();
    ownership::footprint(&root);
    println!(
        "JOINT_CASE {} CLOSED_SOURCE_JOINS_AND_CAPTURES process_reap_required=true",
        case.name()
    );
}
fn live(
    kernel: &Kernel,
    pipeline: &ObservationPipeline,
    label: &str,
    mut ready: impl FnMut() -> bool,
) {
    until(label, || {
        let current = kernel.plan(pipeline);
        current && ready()
    });
}
fn public_phase(
    kernel: &mut Kernel,
    pipeline: &ObservationPipeline,
    reference: &reference::Factory,
    rpi: &rpi::Factory,
    phase: u64,
) -> [u64; 6] {
    live(kernel, pipeline, "public plan gate remains current", || {
        true
    });
    let depth = crate::now_us();
    kernel.accept(pipeline, inputs::delta(depth, 101 + phase));
    let trade = crate::now_us();
    kernel.accept_futures(pipeline, inputs::trade(&kernel.settings, trade, phase));
    let mark = crate::now_us();
    kernel.accept_futures(pipeline, inputs::reference(&kernel.settings, mark));
    let oi = crate::now_us();
    kernel.accept(pipeline, inputs::open_interest(&kernel.settings, oi, phase));
    let liquidation = crate::now_us();
    kernel.accept_futures(pipeline, inputs::liquidation(&kernel.settings, liquidation));
    let sampled = crate::now_us();
    reference.emit(sampled);
    rpi.emit(sampled);
    live(
        kernel,
        pipeline,
        "every public lane consumed fresh phase input",
        || checks::public_ready(pipeline, phase, sampled),
    );
    [depth, trade, mark, oi, liquidation, sampled]
}
