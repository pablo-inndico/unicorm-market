//! Finite representative allocation/scan qualification, never empirical evidence.
use std::time::Instant;
use v2_runtime_core::*;
fn main() {
    let resources = EvidenceResourcePolicy::ActiveWindowV1;
    let mut flow = ExecutedFlowCalculator::with_resource_policy(120_000_000, resources);
    for i in 0..resources.executed_flow_capacity() {
        let at = 1 + i as u64 * 900;
        flow.observe(&AggressorTradeEvent {
            source: SourceIdentity {
                venue: SourceVenue::FuturesPerpetual,
                instrument: "BTCUSDT".into(),
                sequence: i as u64 + 1,
                event_time_us: at,
                receive_time_us: at,
                source_revision: 1,
                source_fingerprint: 1,
            },
            side: AggressorSide::Buy,
            price: 44000.,
            quantity: 0.01,
        });
    }
    let mut costs = Vec::with_capacity(128);
    let total = Instant::now();
    for _ in 0..128 {
        assert!(
            total.elapsed().as_secs() < 2,
            "finite resource qualification deadline"
        );
        let started = Instant::now();
        std::hint::black_box(flow.snapshot(117_963_901, 3_000_000));
        costs.push(started.elapsed().as_micros());
    }
    costs.sort_unstable();
    let slots = flow.allocated_event_capacity();
    let representative = slots * std::mem::size_of::<AggressorTradeEvent>()
        + flow.retained_events() * "BTCUSDT".len();
    println!(
        "policy={} retained={} allocated_slots={} representative_trade_storage_bytes={} samples=128 p50_us={} p95_us={} max_us={}",
        resources.version(),
        flow.retained_events(),
        slots,
        representative,
        costs[64],
        costs[121],
        costs[127]
    );
    assert!(representative < 64 * 1024 * 1024);
    assert!(
        costs[121] <= 1000,
        "full-capacity scan exceeds the fixed engineering1ms p95 limit"
    );
}
