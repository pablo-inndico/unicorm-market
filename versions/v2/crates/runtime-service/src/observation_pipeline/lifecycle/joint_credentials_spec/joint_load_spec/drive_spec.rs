//! Producer pacing never waits for an observation, evidence, or presentation drain.
use super::{fixture::Fixture, inputs, schedule};
use std::time::{Duration, Instant};
use v2_market_observation::ObservationFamily as F;

#[derive(Default)]
pub(super) struct Counts {
    pub trades: u64,
    pub references: u64,
    pub liquidations: u64,
    pub samples: u64,
    pub rpi: u64,
    pub canonical: u64,
    pub late_ticks: u64,
    pub prebinding_not_ready: u64,
}
pub(super) fn run(f: &Fixture, duration_ms: u64) -> Counts {
    assert!(duration_ms <= schedule::DURATION_MS);
    let mut counts = Counts::default();
    let start = Instant::now();
    let end = crate::now_us() - 10_000;
    for tick in 0..duration_ms {
        let deadline = start + Duration::from_millis(tick);
        while Instant::now() < deadline {
            std::thread::sleep(
                deadline
                    .saturating_duration_since(Instant::now())
                    .min(Duration::from_micros(100)),
            );
        }
        if deadline.elapsed() >= Duration::from_millis(1) {
            counts.late_ticks += 1;
        }
        for _ in 0..schedule::due(F::ExecutedTrade, tick) {
            counts.trades += 1;
            accept_futures(
                f,
                market_input(0, &f.kernel.settings, crate::now_us(), counts.trades),
            );
            counts.canonical += 1;
        }
        for _ in 0..schedule::due(F::ReferencePrice, tick) {
            accept_futures(f, market_input(1, &f.kernel.settings, crate::now_us(), 0));
            counts.references += 1;
            counts.canonical += 1;
        }
        for _ in 0..schedule::due(F::ForcedLiquidation, tick) {
            accept_futures(f, market_input(2, &f.kernel.settings, crate::now_us(), 0));
            counts.liquidations += 1;
            counts.canonical += 1;
        }
        for _ in 0..schedule::due(F::CurrentOpenInterest, tick) {
            counts.samples += 1;
            let now = crate::now_us();
            let rejection = crate::workers_market::accept_polled_event(
                &f.kernel.state,
                &f.kernel.projection,
                &f.kernel.evidence,
                Some(inputs::open_interest(
                    &f.kernel.settings,
                    now,
                    counts.samples,
                )),
                None,
                &f.pipeline,
            );
            assert!(rejection.is_none());
            counts.canonical += 1;
            let ratio = 1.0 + counts.samples as f64 / 100.0;
            counts.prebinding_not_ready += admit("F1", || f.f1.emit(crate::now_us(), end, ratio));
            counts.prebinding_not_ready += admit("F2", || {
                match f.f2.emit_period(crate::now_us(), end, ratio) {
                    Ok(_) => true,
                    Err(v2_market_data_binance::positioning::TopTraderAccountCustodyError::Unavailable) => false,
                    Err(error) => panic!("F2 unexpected admission failure: {error:?}"),
                }
            });
            counts.prebinding_not_ready += admit("F3", || {
                match f.f3.emit_period(crate::now_us(), end, ratio) {
                    Ok(_) => true,
                    Err(v2_market_data_binance::positioning::TopTraderPositionCustodyError::Unavailable) => false,
                    Err(error) => panic!("F3 unexpected admission failure: {error:?}"),
                }
            });
            f.reference.emit(now);
        }
        for _ in 0..schedule::due(F::RpiDepth, tick) {
            assert!(
                f.rpi.emit(crate::now_us()),
                "bounded RPI fixture input refused"
            );
            counts.rpi += 1;
        }
        let mut state = f.kernel.state.lock().unwrap();
        state.runtime.supervise_open_positions_at(crate::now_us());
    }
    println!(
        "JOINT_LOAD_FIXTURE_DURATION scheduled_ms={duration_ms} actual_us={} late_one_ms_ticks={} prebinding_not_ready_attempts={}",
        start.elapsed().as_micros(),
        counts.late_ticks,
        counts.prebinding_not_ready
    );
    counts
}
fn admit(label: &str, mut send: impl FnMut() -> bool) -> u64 {
    let deadline = Instant::now() + Duration::from_millis(5);
    let mut not_ready = 0;
    while !send() {
        not_ready += 1;
        assert!(
            Instant::now() < deadline,
            "{label} prebinding not ready for5ms"
        );
        std::thread::yield_now();
    }
    not_ready
}
fn accept_futures(f: &Fixture, event: v2_market_data_binance::ParsedFuturesEvent) {
    let before = f.kernel.state.lock().unwrap().runtime.canonical_revision();
    let diagnostic = (before == 3).then(|| format!("{event:?}"));
    assert!(
        crate::workers_market::accept_polled_futures_event(
            &f.kernel.state,
            &f.kernel.projection,
            &f.kernel.evidence,
            Some(event),
            &f.pipeline
        )
        .is_none()
    );
    assert_eq!(
        f.kernel.state.lock().unwrap().runtime.canonical_revision(),
        before + 1,
        "actual canonical acceptance did not occur; first input={diagnostic:?}"
    );
}

// The accepted credential-isolation helper uses the legacy Public route. This
// new campaign captures Market at parsing; never relabel a parsed companion.
pub(super) fn market_input(
    kind: usize,
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    now: u64,
    sequence: u64,
) -> v2_market_data_binance::ParsedFuturesEvent {
    use v2_market_data_binance::{
        AdapterConfig, SourceProvenanceAuthority, parse_event_with_companion,
    };
    const RAW: [&str; 3] = [
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/binance/joint-credentials/trade.json"
        )),
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/binance/joint-credentials/reference.json"
        )),
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/binance/joint-credentials/liquidation.json"
        )),
    ];
    let mut data: serde_json::Value = serde_json::from_str(RAW[kind]).unwrap();
    data["E"] = ((now - 2000) / 1000).into();
    match kind {
        0 => data["a"] = sequence.into(),
        1 => data["T"] = ((now + 28_800_000_000) / 1000).into(),
        2 => data["o"]["T"] = ((now - 3000) / 1000).into(),
        _ => unreachable!(),
    }
    parse_event_with_companion(
        &data.to_string(),
        now,
        &AdapterConfig::btcusdt_market(),
        1,
        inputs::grid(),
        &SourceProvenanceAuthority::new(settings.revision(), settings.fingerprint()),
    )
    .unwrap()
    .unwrap()
}
