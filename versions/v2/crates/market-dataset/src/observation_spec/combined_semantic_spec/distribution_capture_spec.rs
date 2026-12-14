//! Tiny native measurements, not retained-session restoration or a load gate.
use super::*;
use std::{path::Path, time::Instant};
use v2_runtime_core::LatencyWindow;

fn emit(category: &str, w: &LatencyWindow, bookends: &str, c: &Capture) {
    let v = w.distribution();
    println!(
        "TIMING_CATEGORY {}",
        serde_json::json!({"category":category,"unit":"us",
        "bookends":bookends,"clock":"monotonic Instant","input_origin":"controlled native tiny capture",
        "source_quality":"reference and partial-liquidation only; other families absent, not zero",
        "revision":c.settings.revision(),"fingerprint":c.settings.fingerprint(),
        "count":v.count,"capacity":v.capacity,"p50_us":v.p50_us,"p95_us":v.p95_us,
        "p99_us":v.p99_us,"max_us":v.max_us,"readiness":v.readiness.as_str(),
        "quantile":"existing LatencyWindow ceil((n-1)*p/100) index; bounded window",
        "resolution":"microsecond floor","not_qualification":"not combined10x/durability-throughput or recovery"})
    );
}
fn bytes(root: &Path) -> u64 {
    fs::read_dir(root)
        .unwrap()
        .map(|entry| {
            let p = entry.unwrap().path();
            let m = fs::symlink_metadata(&p).unwrap();
            assert!(!m.is_symlink());
            if m.is_dir() { bytes(&p) } else { m.len() }
        })
        .sum()
}
fn verify(c: &Capture) {
    for family in [
        ObservationFamily::ReferencePrice,
        ObservationFamily::ForcedLiquidation,
    ] {
        let read = read_observation_family(
            &c.root,
            &c.id,
            c.settings.revision(),
            c.settings.fingerprint(),
            family,
        )
        .unwrap();
        assert_eq!(read.records.len(), 1);
        assert!(read.incomplete.is_none());
        assert!(read.losses.is_empty());
        assert_eq!(read.lineage_overflow, 0);
    }
    assert!(
        bytes(&c.root) + bytes(&c.base) < 8 * 1024 * 1024,
        "tiny capture exceeded8MiB"
    );
}
#[test]
#[ignore = "scope350 finite distribution characterization; run once explicitly"]
fn record_verified_companion_batch_close_distribution() {
    let mut times = LatencyWindow::new(20);
    for _ in 0..20 {
        let mut c = Capture::new();
        let reference = reference(&c);
        let liquidation = liquidation(&c);
        let started = Instant::now();
        c.record(reference);
        c.record(liquidation);
        c.close();
        verify(&c);
        times.observe(u64::try_from(started.elapsed().as_micros()).unwrap());
        if times.distribution().count == 20 {
            emit(
                "companion_recorder",
                &times,
                "before admission of2rows -> close/nativejoins + verified readback; setup excluded, readback included, not isolated fsync",
                &c,
            );
        }
        // Capture::drop removes this batch's complete owned roots before next batch.
    }
    assert_eq!(times.distribution().count, 20);
}
#[test]
#[ignore = "scope350 finite distribution characterization; run once explicitly"]
fn record_actual_semantic_replay_distribution() {
    let mut c = Capture::new();
    c.record(reference(&c));
    c.record(liquidation(&c));
    c.close();
    verify(&c);
    let mut times = LatencyWindow::new(32);
    for _ in 0..32 {
        let started = Instant::now();
        let result = c.replay(Request::default()).unwrap();
        times.observe(u64::try_from(started.elapsed().as_micros()).unwrap());
        assert!(std::sync::Arc::ptr_eq(&c.settings, &result.settings));
        assert!(matches!(result.reference, O::Reconstructed(_)));
        assert!(matches!(result.liquidation, O::Reconstructed(_)));
        assert_eq!(result.items.len(), 3);
    }
    assert_eq!(times.distribution().count, 32);
    emit(
        "replay",
        &times,
        "before actual combined::replay_capture -> complete result; native reads/recompute included; result checks outside elapsed",
        &c,
    );
}
