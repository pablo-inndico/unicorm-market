//! Fresh6.6 regressions; accepted qualification test bodies are not replayed.
use analysis_qualification_proof::*;
use analysis_tui_proof::{fixture, lane::Capture};
use std::cell::Cell;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::compose_unadmitted;
use v2_runtime_core::*;
#[allow(
    dead_code,
    reason = "compile actual private lineage for a focused metadata regression"
)]
#[path = "../../../crates/runtime-service/src/analysis_provider/lineage.rs"]
mod lineage;

fn depth(h: &mut fixture::Harness, seed: &BookInput, generation: u64, seq: u64) {
    h.now += h.settings.operation_profile().policy.decision_cadence_us;
    let mut market = (*seed.market).clone();
    market.source_generation = generation;
    market.last_update_id = seq;
    market.last_exchange_time_us = h.now;
    market.last_receive_time_us = h.now;
    let context = h.context.sample_at(h.now, &market, None);
    let event = MarketEvent::Depth(DepthDelta {
        symbol: market.symbol.clone(),
        first_update_id: seq,
        final_update_id: seq,
        previous_final_update_id: Some(seq.saturating_sub(1)),
        source_generation: generation,
        grid: market.grid,
        bids: Vec::new(),
        asks: Vec::new(),
        exchange_time_us: h.now,
        received_time_us: h.now,
    });
    h.owner.prepare_loss_scan();
    h.owner.losses_drained();
    h.owner.begin();
    h.stage.apply(&event, &market, &context);
    assert_eq!(h.stage.snapshot().liquidity.quality.loss_count, 0);
    h.owner
        .observe_event(&h.settings, &event, &market, h.stage.snapshot());
    h.stage.refresh_context(h.now, &context);
    h.owner
        .observe_context(&h.settings, &context, &market, h.now);
    *h.raw.write().unwrap() = h.stage.snapshot().clone();
    h.owner.finish(&h.stage, h.now, true);
}
fn liquidity(h: &fixture::Harness) -> Option<EvidenceLineage> {
    let read = h.reader.read(&h.settings, h.now).unwrap();
    assert!(Arc::ptr_eq(&read.input.settings, &h.settings));
    read.input.evidence.as_ref().unwrap().liquidity.clone()
}
fn next(w: &mut World) -> BookInput {
    let k = w.native.now
        / w.native
            .settings
            .operation_profile()
            .policy
            .decision_cadence_us;
    let input = w.native.step(k - 10000 + 1);
    w.authority = w.native.authority(&input);
    input
}

#[test]
fn lower_sequence_new_generation_recovers_without_a_cross_generation_predecessor() {
    let mut h = fixture::Harness::new();
    let seed = h.step(0);
    let mut owner = lineage::PairLineage::default();
    let mut native = h.stage.snapshot().clone();
    let mut market = (*seed.market).clone();
    for (generation, sequence) in [(1, 100), (2, 1), (2, 2)] {
        h.now += 1;
        market.source_generation = generation;
        market.last_update_id = sequence;
        market.last_exchange_time_us = h.now;
        market.last_receive_time_us = h.now;
        native.liquidity.event_time_us = h.now;
        native.liquidity.receive_time_us = h.now;
        native.generated_at_us = h.now;
        owner.observe(&h.settings, &market, &native);
        if sequence == 1 {
            assert!(owner.export(&h.settings, &native, h.now).is_none());
        }
    }
    let pair = owner
        .export(&h.settings, &native, h.now)
        .expect("qualified new1→2 must recover below old100");
    assert_eq!(pair.current.current.generation, 2);
    assert_eq!(pair.current.current.sequence, 2);
    let previous = pair.previous.unwrap();
    assert_eq!(previous.current.generation, 2);
    assert_eq!(previous.current.sequence, 1);
    assert_eq!(pair.current.window_generation, None);
    let accepted = owner.last.as_ref().unwrap().0.clone();
    for sequence in [2, 1] {
        h.now += 1;
        market.last_update_id = sequence;
        market.last_exchange_time_us = h.now;
        market.last_receive_time_us = h.now;
        native.liquidity.event_time_us = h.now;
        native.liquidity.receive_time_us = h.now;
        owner.observe(&h.settings, &market, &native);
        assert!(Arc::ptr_eq(&owner.last.as_ref().unwrap().0, &accepted));
    }
}

#[test]
fn actual_native_owner_recovers_after_the_new_generation_has_two_qualified_points() {
    let mut h = fixture::Harness::new();
    let seed = h.step(0);
    h.stage = MarketEvidenceStage::from_settings(Some(h.settings.clone()));
    h.owner = analysis_tui_proof::analysis_provider::NativeOwner::new(h.reader.clone());
    for (generation, sequence) in [(1, 99), (1, 100), (2, 1), (2, 2), (2, 3)] {
        depth(&mut h, &seed, generation, sequence);
        if generation == 2 && sequence == 1 {
            assert_eq!(h.stage.snapshot().liquidity.event_time_us, 0);
            assert!(liquidity(&h).is_none(), "no cross-generation difference");
        }
    }
    let pair = liquidity(&h).expect("two qualified native differences must recover");
    assert_eq!(pair.current.current.generation, 2);
    assert_eq!(pair.current.current.sequence, 3);
    assert_eq!(pair.previous.unwrap().current.sequence, 2);
    assert_eq!(
        h.stage.snapshot().liquidity.quality.observation_span_us,
        2 * h.settings.operation_profile().policy.decision_cadence_us
    );
}

#[test]
fn final_failure_commit_retries_status_without_recomputing_the_suppressed_key() {
    let mut w = World::new();
    let input = next(&mut w);
    let authority = w.authority.clone();
    let cache = w.cache.clone();
    let rejected = cache.lock().unwrap().rejected;
    let mut held = None;
    w.worker.tick_with(
        Capture::Input(input.clone()),
        authority.assessed_at_us,
        |_, _| {
            held = Some(cache.lock().unwrap());
            Err(InputReason::Capacity)
        },
        || 100,
        || Some(authority.clone()),
    );
    drop(held);
    let calls = Cell::new(0);
    for _ in 0..4 {
        w.worker.tick_with(
            Capture::Input(input.clone()),
            authority.assessed_at_us,
            |_, _| {
                calls.set(calls.get() + 1);
                Err(InputReason::WrongModel)
            },
            || 100,
            || Some(authority.clone()),
        );
    }
    assert_eq!(calls.get(), 0, "a suppressed job must not run again");
    let c = cache.lock().unwrap();
    assert_eq!(c.running_since_us, None, "completion marker must retire");
    assert_eq!(c.analysis_status, "UNAVAILABLE");
    assert_eq!(c.analysis_reason, InputReason::Capacity);
    assert_eq!(
        c.rejected,
        rejected + 1,
        "one failed job, not one per replay"
    );
    assert!(c.analysis.is_none());
    assert!(c.analysis_owned_bytes <= ANALYSIS_TOTAL_BYTES);
    assert!(Arc::ptr_eq(
        c.settings.as_ref().unwrap(),
        &w.native.settings
    ));
    assert_eq!(c.fence, authority.fence);
    assert_eq!(c.source, Some(authority.source));
    drop(c);
    let frame = w.frame();
    let view = frame.sections.assessment.unwrap();
    assert_eq!(view.status, "UNAVAILABLE");
    assert_eq!(view.reason, "CAPACITY");
    assert!(view.explanation.is_none());
}

#[test]
fn a_committed_failure_keeps_its_independent_book_on_an_unchanged_retry() {
    let mut w = World::new();
    let input = next(&mut w);
    let a = w.authority.clone();
    w.worker.tick_with(
        Capture::Input(input.clone()),
        a.assessed_at_us,
        |_, _| Err(InputReason::Capacity),
        || 100,
        || Some(a.clone()),
    );
    let book = w.cache.lock().unwrap().snapshot.clone().unwrap();
    let counts = w.cache.lock().unwrap().rejected;
    w.worker.tick_with(
        Capture::Input(input),
        a.assessed_at_us,
        |_, _| panic!("suppressed work must not be recomputed"),
        || 100,
        || Some(a.clone()),
    );
    let c = w.cache.lock().unwrap();
    assert!(Arc::ptr_eq(c.snapshot.as_ref().unwrap(), &book));
    assert_eq!(c.rejected, counts);
    assert_eq!(c.running_since_us, None);
}

#[test]
fn a_lost_success_is_dropped_then_recomputed_against_current_authority() {
    let mut w = World::new();
    let input = next(&mut w);
    let a = w.authority.clone();
    let cache = w.cache.clone();
    let mut held = None;
    let mut retired = None;
    w.worker.tick_with(
        Capture::Input(input.clone()),
        a.assessed_at_us,
        |i, c| {
            let result = compose_unadmitted(i, c)?;
            retired = Some(Arc::downgrade(&result));
            held = Some(cache.lock().unwrap());
            Ok(result)
        },
        || 100,
        || Some(a.clone()),
    );
    drop(held);
    assert!(retired.unwrap().upgrade().is_none());
    assert!(cache.lock().unwrap().analysis.is_none());
    let calls = Cell::new(0);
    w.worker.tick_with(
        Capture::Input(input),
        a.assessed_at_us,
        |i, c| {
            calls.set(calls.get() + 1);
            compose_unadmitted(i, c)
        },
        || 100,
        || Some(a.clone()),
    );
    assert_eq!(calls.get(), 1);
    let current = w.current();
    assert!(Arc::ptr_eq(&current.settings, &w.native.settings));
    assert_eq!(cache.lock().unwrap().running_since_us, None);
}

#[test]
fn suppressed_replay_rechecks_current_settings_and_disable_authority() {
    for foreign_settings in [false, true] {
        let mut w = World::new();
        let input = next(&mut w);
        let a = w.authority.clone();
        w.worker.tick_with(
            Capture::Input(input.clone()),
            a.assessed_at_us,
            |_, _| Err(InputReason::Capacity),
            || 100,
            || Some(a.clone()),
        );
        let mut current = a.clone();
        if foreign_settings {
            let mut candidate = w.native.settings.candidate().clone();
            candidate.leverage += 1.0;
            current.settings = SettingsPort::new().apply(candidate).unwrap();
        } else {
            current.enabled = false;
        }
        w.worker.tick_with(
            Capture::Input(input),
            a.assessed_at_us,
            |_, _| panic!("superseded suppression must not run"),
            || 100,
            || Some(current),
        );
        let c = w.cache.lock().unwrap();
        assert_eq!(c.analysis_status, "SUPERSEDED");
        assert!(c.analysis.is_none() && c.snapshot.is_none() && c.settings.is_none());
        assert!(c.fence.is_none() && c.source.is_none());
        assert_eq!(c.running_since_us, None);
    }
}
