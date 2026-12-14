//! Short paired timing evidence; never a replacement for the failed60s wall gate.
use super::*;
use crate::observation_pipeline_spec::processing_timing_spec::actual_owner as timing;

fn report(
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    s: &v2_market_observation::ObservationSnapshot,
) {
    for index in [
        usize::from(ObservationFamily::TopTraderPositionRatio.code() - 1),
        0,
    ] {
        let family = &s.families[index];
        println!(
            "F3_SHORT_FAMILY=family={:?};observed={};lost={};queue_max_us={};item_body_wall_max_us={}",
            family.family,
            family.observed,
            family.lost,
            family.telemetry.queue_age_max_us,
            family.telemetry.processing_latency_max_us
        );
    }
    let snapshot = timing::snapshot().expect("cold configured diagnostic context");
    println!("F3_SHORT_TIMING={snapshot:?}");
    assert_eq!(
        snapshot.settings_identity,
        (settings.revision(), settings.fingerprint())
    );
    assert!(
        snapshot.available,
        "missing/invalid clocks or scope: {snapshot:?}"
    );
    println!(
        "F3_SHORT_SCOPE=qualification=false;whole_owner_units=true;item_body_is_narrower=true;instrumentation_enabled=true;native_sequence_zero_is_unreported=true;cpu_wait_subtracted=false;flags={};missed_diagnostics={}",
        snapshot.flags, snapshot.missed_diagnostics
    );
}

#[test]
#[ignore = "short isolated diagnostic only; exact current artifact/resource admission"]
fn short_f3_actual_owner_reports_paired_wall_cpu_and_scope_without_qualifying_load() {
    assert!(!cfg!(debug_assertions));
    let mut f = ObservationPipeline::top_position_async_diagnostic_fixture();
    let started = Instant::now();
    let mut max_late_us = 0;
    for tick in 0..60_u64 {
        let deadline = started + Duration::from_micros(tick * 50_000);
        if let Some(wait) = deadline.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
        max_late_us = max_late_us.max(
            Instant::now()
                .saturating_duration_since(deadline)
                .as_micros(),
        );
        f.emit(4.0 + f64::from((tick % 2) as u32));
        if tick % 20 == 19 {
            f.peer();
        }
    }
    if let Some(wait) = (started + Duration::from_secs(3)).checked_duration_since(Instant::now()) {
        std::thread::sleep(wait);
    }
    let snapshot = f.drain(62, 3);
    println!(
        "F3_SHORT_SCHEDULE=real_elapsed_us={};stress=60;seeds=2;peers=3;max_late_us={max_late_us};per_tick_drain=false",
        started.elapsed().as_micros()
    );
    report(&f.settings, &snapshot);
    f.verify(&snapshot, 62, 3);
    let (drop_us, receipt_us) = f.finish();
    println!(
        "F3_SHORT_CLOSED=drop_wall_us={drop_us};receipt_wait_us={receipt_us};final_timing={:?}",
        timing::snapshot()
    );
}
