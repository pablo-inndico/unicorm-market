//! F3-enabled full operator encoding/cache cost; source I/O is not part of this profile.
use super::*;
use v2_runtime_core::{
    FileSettingsRepository, MarketVisualSnapshot, SessionRuntime, decode_operator_snapshot,
    encode_operator_snapshot,
};
fn profile() -> (Fixture, SettingsPort) {
    let port = SettingsPort::new();
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.dataset_policy.enabled = false;
    c.observation_policy.companion_recording_enabled = false;
    c.observation_policy.top_trader_position_ratio_sampler = true;
    assert!(c.observation_policy.top_trader_position_ratio_sampler);
    assert!(!c.observation_policy.top_trader_account_ratio_sampler);
    c.observation_policy.executed_trade_bridge = true;
    c.observation_policy.operator_appendix_enabled = true;
    c.observation_policy.sampled_queue_capacity = 32;
    let settings = port.apply(c).unwrap();
    let authority = CaptureBindingAuthority::default();
    let (ingress, receiver) =
        ObservationIngress::bounded_linked(settings.clone(), None, authority.clone());
    let (audit, audit_receiver) = OpenInterestAuditIngress::bounded_with_gate(
        4,
        authority.clone(),
        ingress.publication_gate(),
    );
    let history = Arc::new(OpenInterestHistorySupervisor::start().unwrap());
    let context = ObservationOwnerContext {
        recording_root: None,
        base_recorder_status: None,
        current_open_interest_status: Arc::new(RwLock::new(None)),
        history_supervisor: history.clone(),
        audit_ingress: audit,
        audit_receiver,
        capture_authority: authority,
    };
    let state = OwnerState::new(
        receiver,
        ingress,
        settings.clone(),
        ObservationCache::new(),
        Arc::new(AtomicBool::new(true)),
        context,
    );
    let mut f = Fixture {
        owner: Some(state),
        history: Some(history),
        settings,
        end: crate::now_us() - 1000,
        sequence: 0,
        closing: false,
        closed: false,
    };
    for (end, ratio) in [(f.end - PERIOD, 1.0), (f.end, 4.0)] {
        let input = f.fact(end, ratio);
        f.admit(input).unwrap();
        assert!(f.consume());
    }
    let healthy = observation(&f.settings, true);
    f.admit(healthy).unwrap();
    assert!(f.consume());
    let snapshot = f.publish();
    f.verify(&snapshot, 2, 4.0);
    (f, port)
}
fn stats(label: &str, values: &mut [u128], mean: u128, limit: u128) {
    assert_eq!(values.len(), 10_000);
    values.sort_unstable();
    let (p95, p99, max) = (values[9499], values[9899], values[9999]);
    println!(
        "F3_OPERATOR_TIMING=population={label};samples=10000;mean_ns={mean};p95_ns={p95};p99_ns={p99};wall_max_ns={max}"
    );
    assert!(
        mean < limit && p99 < limit,
        "{label} violates original mean/p99 budget"
    );
}
#[test]
#[ignore = "release-only actual F3 owner/native history and full operator wire; exact isolated admission"]
fn f3_enabled_full_operator_encoding_and_cache_stay_inside_original_budgets() {
    assert!(!cfg!(debug_assertions));
    let (mut f, port) = profile();
    let snapshot = f.state().cache.try_snapshot().unwrap();
    assert!(snapshot.top_position.is_some());
    let bound = f
        .settings
        .candidate()
        .observation_policy
        .max_operator_appendix_bytes;
    let runtime = SessionRuntime::new(port.clone(), 2);
    assert!(Arc::ptr_eq(
        runtime.applied_settings_snapshot().unwrap(),
        &f.settings
    ));
    assert!(Arc::ptr_eq(&port.accepted_snapshot().unwrap(), &f.settings));
    let state = crate::RuntimeState {
        settings: port,
        runtime,
        staged: f.settings.candidate().clone(),
        repository: FileSettingsRepository::new(
            std::env::temp_dir().join("unused-f3-wire.snapshot"),
        ),
        status: "synthetic F3 wire benchmark".into(),
        market_status: None,
        futures_market_status: None,
        spot_status: None,
        open_interest_status: None,
        market_enabled: true,
    };
    let mut base = crate::snapshot(&state, MarketVisualSnapshot::unavailable(120_000_000), 0);
    assert_eq!(
        (base.applied_revision, base.applied_fingerprint),
        (Some(f.settings.revision()), Some(f.settings.fingerprint()))
    );
    base.observation_appendix =
        crate::observation_pipeline::status::encode_operator_appendix(&snapshot, None, bound);
    let appendix = base.observation_appendix.as_ref().unwrap();
    let hex = appendix.rsplit(':').next().unwrap();
    let body = String::from_utf8(
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect(),
    )
    .unwrap();
    assert!(body.contains(";tp1,1,"));
    assert!(body.len() <= bound);
    let wire = encode_operator_snapshot(&base);
    let roundtrip = decode_operator_snapshot(&wire).unwrap();
    assert_eq!(
        encode_operator_snapshot(&roundtrip),
        wire,
        "complete operator frame did not round-trip"
    );
    assert_eq!(roundtrip.observation_appendix, base.observation_appendix);
    let mut encode = Vec::with_capacity(10_000);
    let began = Instant::now();
    for _ in 0..10_000 {
        let started = Instant::now();
        base.observation_appendix =
            crate::observation_pipeline::status::encode_operator_appendix(&snapshot, None, bound);
        std::hint::black_box(encode_operator_snapshot(&base));
        encode.push(started.elapsed().as_nanos());
    }
    let mean_encode = began.elapsed().as_nanos() / 10_000;
    let published = RwLock::new(base.clone());
    let mut cache = Vec::with_capacity(10_000);
    let began = Instant::now();
    for _ in 0..10_000 {
        let started = Instant::now();
        crate::publish_operator_cache(&published, base.clone());
        cache.push(started.elapsed().as_nanos());
    }
    let mean_cache = began.elapsed().as_nanos() / 10_000;
    assert_eq!(
        published.read().unwrap().observation_appendix,
        base.observation_appendix
    );
    stats(
        "appendix_plus_full_operator_encode",
        &mut encode,
        mean_encode,
        250_000,
    );
    stats("tp1_enabled_operator_cache", &mut cache, mean_cache, 50_000);
    println!(
        "F3_OPERATOR_WIRE=enabled=true;tp1=true;settings_arc_exact=true;configured_byte_bound={bound};frame_bytes={};recording=false;source_io=false;measurement_unit=ns",
        encode_operator_snapshot(&base).len()
    );
    f.close();
    assert!(f.closed && f.owner.is_none() && f.history.is_none());
}
