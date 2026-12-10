//! Read only after actual owner/source joins; never mistake empty queues for finish.
use super::{CONTEXT, state};
use crate::observation_pipeline::CaptureBindingFailureReason;
use std::sync::atomic::Ordering;
use v2_market_observation::ObservationFamily as F;
/// Read only after actual owner joins; preserve every failed numerical gate.
pub(crate) fn finish(expected: [u64; 12]) -> Vec<String> {
    let mut failures = Vec::new();
    let r = CONTEXT.get().unwrap();
    assert_eq!(
        r.busy.load(Ordering::Acquire),
        0,
        "measurement callback busy/foreign Settings"
    );
    let mut ordinary = r.ordinary.lock().unwrap();
    let mut rpi = r.rpi.lock().unwrap();
    assert_eq!(
        (ordinary.flags, rpi.flags),
        (0, 0),
        "invalid or missing callback"
    );
    assert!(
        ordinary.pending.is_none() && rpi.pending.is_none(),
        "unfinished measured work"
    );
    for f in F::ALL {
        let i = state::index(f);
        let source = if f == F::RpiDepth {
            &mut *rpi
        } else {
            &mut *ordinary
        };
        for class in 0..2 {
            let w = &mut source.rows[i][class];
            assert_eq!(
                (w.begun, w.ended, w.completed),
                (w.completed, w.completed, w.completed)
            );
            assert_eq!(w.interrupted, 0);
            if f != F::RpiDepth {
                assert_eq!(
                    w.capture_bound + w.capture_unbound,
                    w.completed,
                    "binding witness coverage"
                );
            }
            let q = w.queue.finish();
            let b = w.body.finish();
            assert_eq!(
                (q.count, b.count),
                (w.completed as usize, w.completed as usize)
            );
            println!(
                "JOINT_DISTRIBUTION {}",
                serde_json::json!({"family":f.code(),
                "class":if class==0 {"facts"}else{"quality"},"queue":q.json(),"body":b.json(),
                "body_interval":if f==F::RpiDepth {"item_including_recorder_admission"}
                    else{"literal_before_generic_persist_or_explicit_early_return"},
                "early":w.early,"completed":w.completed,"burst_completed":w.burst,
                "capture_bound":w.capture_bound,"capture_unbound":w.capture_unbound,
                "body_cpu_wall":w.paired.json()})
            );
            if class == 0 {
                assert_eq!(
                    w.completed, expected[i],
                    "wrong actual fact population {f:?}"
                );
            }
            if w.completed > 0 {
                assert_eq!(
                    w.paired.count, w.completed,
                    "body CPU/wall pair coverage {f:?}/{class}"
                );
                assert_eq!(
                    (w.paired.missing, w.paired.regressed, w.paired.invalid),
                    (0, 0, 0),
                    "invalid body CPU/wall evidence {f:?}/{class}"
                );
                if !q.below(50_000, 50_000, 50_000, Some(250_000)) {
                    failures.push(format!("queue budget {f:?}/{class}: {q:?}"));
                }
                if !b.below(1000, 1000, 2000, Some(5000)) {
                    failures.push(format!("body budget {f:?}/{class}: {b:?}"));
                }
            }
            if class == 0 && f != F::DerivedMetric {
                let floor = match f {
                    F::ExecutedTrade => 125_000,
                    F::RpiDepth => 6250,
                    F::ReferencePrice | F::ForcedLiquidation => 1250,
                    _ => 63,
                };
                if w.burst < floor {
                    failures.push(format!("actual burst service below125% {f:?}: {}", w.burst));
                }
            }
        }
    }
    for (header, ordinal, reason) in &ordinary.unbound {
        println!(
            "JOINT_UNBOUND_CAPTURE {}",
            serde_json::json!({"family":header.family.code(),"class":state::class(*header),
            "owner_family_ordinal":ordinal,"source":format!("{:?}",header.sample.source),
            "event_time_us":header.sample.event_time_us,"receive_time_us":header.sample.receive_time_us,
            "provider_sequence":header.sample.provider_sequence,"boundary":"ordinary_processing_binding_unavailable","origin_reason":reason.unwrap_or(CaptureBindingFailureReason::Unobserved).label()})
        );
    }
    println!(
        "JOINT_COMPLETION fenced={} unfenced={}",
        ordinary.fenced, ordinary.unfenced
    );
    assert_eq!(r.handoffs.flags.load(Ordering::Acquire), 0);
    for f in [
        F::ExecutedTrade,
        F::ReferencePrice,
        F::ForcedLiquidation,
        F::CurrentOpenInterest,
    ] {
        let mut locked = r.handoffs.rows[state::index(f)].lock().unwrap();
        let w = &mut *locked;
        let wall = w.wall.finish();
        let cpu = w.cpu.finish();
        println!(
            "JOINT_HANDOFF {}",
            serde_json::json!({"family":f.code(),"calls":w.calls,
            "wall":wall.json(),"cpu":cpu.json(),"allocation_calls":w.allocations,
            "allocated_bytes":if w.allocations==0 {Some(0u64)}else{None},
            "interrupted":w.interrupted,"missing_cpu":w.missing_cpu})
        );
        assert!(w.calls >= expected[state::index(f)]);
        assert_eq!(
            (wall.count, cpu.count),
            (w.calls as usize, w.calls as usize)
        );
        assert_eq!((w.allocations, w.interrupted, w.missing_cpu), (0, 0, 0));
        if !cpu.below(50, 50, 50, Some(250)) {
            failures.push(format!("handoffCPU {f:?}: {cpu:?}"));
        }
        if !wall.below(50, 50, 50, None) {
            failures.push(format!("handoffwall {f:?}: {wall:?}"));
        }
    }
    println!("JOINT_BUDGET_FAILURES {failures:?}");
    failures
}
/// Fact-only ordinary capture unavailability; timer/RPI records are outside this scope.
pub(crate) fn capture_unbound() -> [u64; 12] {
    let ordinary = CONTEXT.get().unwrap().ordinary.lock().unwrap();
    std::array::from_fn(|i| ordinary.rows[i][0].capture_unbound)
}
