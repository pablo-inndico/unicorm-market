//! Identical finite L1000 workload. Wall-clock ages are not the measured spans.
use latency_profile_comparison::{check_settings, local_summary};
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::Arc,
    time::{Instant, SystemTime, UNIX_EPOCH},
};
use v2_runtime_core::*;
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_micros() as u64
}
pub fn run(path: &Path) -> Result<Value, String> {
    let port = SettingsPort::new();
    let settings = port
        .restore(&FileSettingsRepository::new(path))
        .map_err(|e| format!("{e:?}"))?
        .ok_or("NO_SETTINGS")?;
    check_settings(&settings)?;
    let mut runtime = SessionRuntime::new(port, 256);
    for actual in [
        runtime.applied_settings_snapshot(),
        runtime.market_settings_snapshot(),
        runtime.context_settings_snapshot(),
    ] {
        if !actual.is_some_and(|s| Arc::ptr_eq(s, &settings)) {
            return Err("NOT_THE_SAME_FULL_ARC".into());
        }
    }
    let grid = InstrumentGrid::from_increments("0.01", "0.001").unwrap();
    let level = |price, quantity| ExactBookLevel {
        price: PriceTicks(price),
        quantity: QuantityLots(quantity),
    };
    let t = now();
    let seed = MarketEvent::DepthSnapshot(DepthSnapshot {
        symbol: "BTCUSDT".into(),
        last_update_id: 1,
        source_generation: 1,
        grid,
        bids: (0..1000).map(|i| level(6_000_000 - i, 100)).collect(),
        asks: (0..1000).map(|i| level(6_000_001 + i, 100)).collect(),
        exchange_time_us: t,
        received_time_us: t,
    });
    assert_eq!(
        runtime.accept_market_input(&seed).unwrap(),
        MarketApplyOutcome::Accepted
    );
    let mut depth_spans = Vec::with_capacity(1024);
    let mut trade_spans = Vec::with_capacity(3072);
    let started = Instant::now();
    let mut sequence = 1;
    for i in 0..4096 {
        if started.elapsed().as_secs() >= 10 {
            return Err("LOCAL_TIME_BUDGET".into());
        }
        let t = now();
        let event = if i % 4 == 0 {
            sequence += 1;
            MarketEvent::Depth(DepthDelta {
                symbol: "BTCUSDT".into(),
                first_update_id: if sequence == 2 { 1 } else { sequence },
                final_update_id: sequence,
                previous_final_update_id: Some(sequence - 1),
                source_generation: 1,
                grid,
                bids: vec![level(6_000_000, 100 + i)],
                asks: vec![level(6_000_001, 101 + i)],
                exchange_time_us: t,
                received_time_us: t,
            })
        } else {
            MarketEvent::Trade(TradeEvent {
                symbol: "BTCUSDT".into(),
                trade_id: i as u64 + 1,
                price: 60_000.0,
                quantity: 0.001,
                exchange_time_us: t,
                received_time_us: t,
            })
        };
        let call = Instant::now();
        let outcome = std::hint::black_box(runtime.accept_market_input(&event));
        let span = call.elapsed().as_nanos() as u64;
        assert_eq!(outcome.unwrap(), MarketApplyOutcome::Accepted);
        if i % 4 == 0 {
            depth_spans.push(span);
        } else {
            trade_spans.push(span);
        }
    }
    let elapsed_ns = started.elapsed().as_nanos() as u64;
    let book = runtime.market_snapshot();
    Ok(
        json!({"synthetic_only":true,"revision":settings.revision(),"fingerprint":settings.fingerprint(),
        "same_full_arc":true,"elapsed_ns":elapsed_ns,"depth_calls":local_summary(depth_spans),
        "trade_calls":local_summary(trade_spans),"semantic":{"events":runtime.market_events(),
        "revision":runtime.canonical_revision(),"checksum":book.checksum,"gaps":book.gap_count,
        "bids":book.retained_bid_levels,"asks":book.retained_ask_levels,"sequence":book.last_update_id}}),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn local_workload_preserves_l1000_and_shared_settings() {
        let r = super::run(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"),
            "/../../audits/evidence/live-validation-pilot-2026-12-04/settings.snapshot"))).unwrap();
        assert_eq!(r["same_full_arc"], true);
        assert_eq!(r["semantic"]["events"], 4097);
        assert_eq!(r["semantic"]["revision"], 4097);
        assert_eq!(r["semantic"]["bids"], 1000);
        assert_eq!(r["semantic"]["asks"], 1000);
        assert_eq!(r["semantic"]["gaps"], 0);
        assert_eq!(r["depth_calls"]["count"], 1024);
        assert_eq!(r["trade_calls"]["count"], 3072);
    }
}
