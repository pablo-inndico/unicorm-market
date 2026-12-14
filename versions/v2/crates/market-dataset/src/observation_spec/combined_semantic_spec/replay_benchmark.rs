#![cfg(all(test, unix))]
use super::*;
use std::sync::Arc;
use v2_runtime_core::LatencyWindow;

#[path = "replay_benchmark/base.rs"]
mod base;
#[path = "replay_benchmark/capture.rs"]
mod capture;
#[path = "replay_benchmark/facts.rs"]
mod facts;
#[path = "../../../examples/rpi_recorder_service/fixture.rs"]
mod rpi_fixture;

fn reconstructed<'a, T>(name: &str, outcome: &'a O<T>) -> &'a T {
    match outcome {
        O::Reconstructed(value) => value,
        O::Diverged(error) => panic!("COHORT {name}: {error:?}"),
        O::RecordedOnly(reason) => panic!("COHORT {name}: {reason:?}"),
        _ => panic!("COHORT {name}: missing arithmetic reconstruction"),
    }
}

fn check(c: &Capture, r: &crate::combined::SemanticCaptureReplay) -> usize {
    assert!(Arc::ptr_eq(&c.settings, &r.settings));
    assert!(r.diagnostics.divergences.is_empty(), "COHORT diagnostics");
    let expected = [
        (SourceRoute::SpotPublicTrade, 1),
        (SourceRoute::FuturesPublicTrade, 2),
        (SourceRoute::MarkPrice, 1),
        (SourceRoute::FundingPolicy, 1),
        (SourceRoute::ProviderBasis, 2),
        (SourceRoute::CurrentOpenInterest, 2),
        (SourceRoute::HistoricalOpenInterest, 1),
        (SourceRoute::ForcedLiquidation, 1),
        (SourceRoute::GlobalAccountRatio, 2),
        (SourceRoute::TopTraderAccountRatio, 2),
        (SourceRoute::TopTraderPositionRatio, 2),
    ];
    for (route, count) in expected {
        let actual = r
            .items
            .iter()
            .filter(|item| {
                matches!(item,
                    crate::CausalReplayItem::Observation(row)
                        if row.observation.header.sample.source.route == route
                        && row.observation.header.data_class != DataClass::V2DerivedMetric
                )
            })
            .count();
        assert_eq!(actual, count, "COHORT provider route {route:?}");
    }
    for (_, family) in &r.captures {
        assert!(family.losses.is_empty() && family.incomplete.is_none());
        assert_eq!(family.lineage_overflow, 0);
    }
    let _ = reconstructed("reference", &r.reference);
    let oi = reconstructed("current OI", &r.open_interest);
    assert_eq!(oi.relative_change.value, Some(0.1));
    assert_eq!(oi.marked_quote_amount.value, Some(1122.0));
    assert_eq!(
        reconstructed("liquidation", &r.liquidation).retained_samples,
        1
    );
    assert_eq!(
        reconstructed("F1", &r.global_account).series.value,
        Some(2.0)
    );
    assert_eq!(reconstructed("F2", &r.top_account).series.value, Some(2.0));
    assert_eq!(reconstructed("F3", &r.top_position).series.value, Some(2.0));
    let trade = reconstructed("executed", &r.executed_trade);
    assert_eq!(trade.latest.quantity.value, Some(2.0));
    assert_eq!(trade.latest.share.value, Some(0.25));
    let depth = reconstructed("RPI", &r.rpi_depth);
    assert_eq!((depth.applied_observations, depth.quality_records), (2, 2));
    let book = depth.book.as_ref().expect("COHORT independent RPI book");
    assert_eq!((book.last_update_id, book.apply_ordinal), (101, 1));
    for (side, start, direction) in [(&book.bids, 200_010_i64, -1), (&book.asks, 200_011, 1)] {
        assert_eq!(side.len(), 1000);
        for (n, level) in side.iter().enumerate() {
            assert_eq!(level.price.0, start + direction * n as i64);
            assert_eq!(level.quantity.0, 1000);
        }
    }
    assert_eq!(r.rpi_capture.records.len(), 5);
    assert!(matches!(
        r.global_account_publication,
        O::RecordedOnly(L::MissingPublicationContext)
    ));
    assert!(matches!(
        r.top_account_publication,
        O::RecordedOnly(L::MissingPublicationContext)
    ));
    assert!(matches!(
        r.top_position_publication,
        O::RecordedOnly(L::MissingPublicationContext)
    ));
    let base_rows = r
        .items
        .iter()
        .filter(|v| matches!(v, crate::CausalReplayItem::Base(_)))
        .count();
    assert_eq!(base_rows, 5);
    assert_eq!(r.items.len(), 23, "COHORT base5/provider17/timer1");
    r.items.len() + r.rpi_capture.records.len()
}

fn cpu_us() -> u64 {
    let mut value = std::mem::MaybeUninit::<libc::timespec>::uninit();
    // SAFETY: the native clock initializes the correctly sized output on success.
    assert_eq!(
        unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, value.as_mut_ptr()) },
        0
    );
    // SAFETY: the successful clock_gettime call above initialized this value.
    let value = unsafe { value.assume_init() };
    u64::try_from(value.tv_sec).unwrap() * 1_000_000 + u64::try_from(value.tv_nsec).unwrap() / 1000
}

fn peak_rss_bytes() -> u64 {
    let mut value = std::mem::MaybeUninit::<libc::rusage>::uninit();
    // SAFETY: getrusage initializes the correctly sized output on success.
    assert_eq!(
        unsafe { libc::getrusage(libc::RUSAGE_SELF, value.as_mut_ptr()) },
        0
    );
    // SAFETY: the successful getrusage call above initialized this value.
    let native = u64::try_from(unsafe { value.assume_init() }.ru_maxrss).unwrap();
    if cfg!(target_os = "macos") {
        native
    } else {
        native.checked_mul(1024).unwrap()
    }
}

#[test]
#[ignore = "scope619 complete-family offline measurement; explicit finite invocation only"]
fn record_complete_family_replay_throughput() {
    let root = rpi_fixture::OwnedRoot::create();
    let c = capture::full(&root.0);
    let proof = c
        .replay(Request::default())
        .expect("COHORT preflight replay");
    let records = check(&c, &proof);
    drop(proof);
    let mut times = LatencyWindow::new(32);
    let (mut wall_ns, mut cpu) = (0_u128, 0_u64);
    for _ in 0..32 {
        let before_cpu = cpu_us();
        let start = Instant::now();
        let result = c.replay(Request::default()).expect("MEASUREMENT replay");
        let elapsed = start.elapsed();
        cpu += cpu_us().checked_sub(before_cpu).unwrap();
        wall_ns += elapsed.as_nanos();
        times.observe(u64::try_from(elapsed.as_micros()).unwrap());
        assert_eq!(check(&c, &result), records);
        capture::footprint(&root.0);
    }
    let distribution = times.distribution();
    assert_eq!(distribution.count, 32);
    println!(
        "SEMANTIC_REPLAY_MEASUREMENT {}",
        serde_json::json!({
            "cohort":"complete-family controlled capture, normal/RPI L1000",
            "iterations":32,"logical_records_per_call":records,"logical_records":records*32,
            "wall_ns":wall_ns,"logical_records_per_second":records as f64*32.0*1e9/wall_ns as f64,
            "thread_cpu_us":cpu,"p50_us":distribution.p50_us,"p95_us":distribution.p95_us,
        "cpu_scope":"calling thread around replay plus Instant sampling overhead; distinct clock bookends",
            "p99_us":distribution.p99_us,"max_us":distribution.max_us,
            "quantile":"existing LatencyWindow ceil((n-1)*p/100);32samples, not production-tail confidence",
            "scope":"public replay_capture entry through load/validation/recompute/result; checks/drop/setup outside",
            "process_peak_rss_bytes":peak_rss_bytes(),"rss_scope":"whole process including setup, not retained allocation",
            "allocation_accounting":"UNMEASURED","frozen_5d_equivalent":"UNAVAILABLE for this new cohort",
            "setup_rpi_segment_bytes":1_048_576,"runtime_segment_claim":false,
            "publication_witnesses":"absent, RecordedOnly; no live access authority",
            "settings_revision":c.settings.revision(),"settings_fingerprint":c.settings.fingerprint(),
            "not_qualification":"no9.5 or whole9.13 PASS, no provider/network proof"
        })
    );
}
