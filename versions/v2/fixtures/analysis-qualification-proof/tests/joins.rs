use analysis_qualification_proof::*;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};
use v2_analysis_contracts::{analysis_channel::*, *};
use v2_market_analysis::*;

#[test]
fn actual_cached_input_and_full_settings_are_shared_across_the_new_consumers() {
    let w = World::new();
    let d = w.delivery(0);
    let first: Arc<dyn AnalysisHandoffPort> = d.handoff.clone();
    let second = first.clone();
    assert!(Arc::ptr_eq(&first, &second));
    assert!(Arc::ptr_eq(first.settings(), &w.native.settings));
    assert!(Arc::ptr_eq(first.source(), &w.current()));
    assert!(Arc::ptr_eq(&first.source().input, &d.request.source.input));
    let p = FrozenStudyProtocol::v1(
        w.native.settings.clone(),
        d.context.as_of_us,
        MAX_EVALUATION_BYTES,
    )
    .unwrap();
    let mut study = StatisticalStudy::new(p).unwrap();
    study
        .capture_origin(d.request.source.input.clone(), &d.context)
        .unwrap();
    assert!(Arc::ptr_eq(study.settings(), first.settings()));
    assert_eq!(study.recorded(), 1);
    assert_eq!(first.entry_authority(), HandoffEntryAuthority::NotGranted);
    assert_eq!(
        first.risk_authority(),
        HandoffRiskAuthority::RequiresIndependentAssessment
    );
    assert_eq!(
        first.source().opportunity.reason(),
        InputReason::NotAdmitted
    );
    assert!(w.online_bytes() + first.requested_bytes() <= ANALYSIS_TOTAL_BYTES);
}
#[test]
fn downstream_budget_refusals_leave_online_authority_and_existing_wire_unchanged() {
    let w = World::new();
    let d = w.delivery(0);
    let before = w.current();
    let fence = w.native.reader.stable_fence();
    let wire = encode_analysis(&w.frame()).unwrap();
    let mut small = d.context.clone();
    small.available_bytes = 1;
    assert!(prepare_analysis_handoff(d.request.clone(), None, None, &small).is_err());
    let p = FrozenStudyProtocol::v1(w.native.settings.clone(), small.as_of_us, 1).unwrap();
    assert!(StatisticalStudy::new(p).is_err());
    assert!(Arc::ptr_eq(&before, &w.current()));
    assert_eq!(w.native.reader.stable_fence(), fence);
    assert_eq!(encode_analysis(&w.frame()).unwrap(), wire);
    assert_eq!(decode_analysis(&wire).unwrap(), w.frame());
}
#[test]
fn newer_current_authority_revokes_old_delivery_without_rewriting_research_origins() {
    let mut w = World::new();
    let old = w.delivery(0);
    let p = FrozenStudyProtocol::v1(
        w.native.settings.clone(),
        old.context.as_of_us,
        MAX_EVALUATION_BYTES,
    )
    .unwrap();
    let mut study = StatisticalStudy::new(p).unwrap();
    study
        .capture_origin(old.request.source.input.clone(), &old.context)
        .unwrap();
    let origin = study.timeline().rows()[0].clone();
    let provenance = study.records()[0].provenance;
    w.advance(7);
    let current = w.delivery(old.handoff.requested_bytes());
    assert!(
        old.handoff
            .validate(&old.request, None, None, &current.context)
            .is_err()
    );
    study
        .observe(current.request.source.input.clone(), &current.context)
        .unwrap();
    assert_eq!(study.timeline().rows()[0].origin, origin.origin);
    assert_eq!(study.timeline().rows()[0].deadline_us, origin.deadline_us);
    assert_eq!(study.records()[0].provenance, provenance);
    assert!(matches!(
        study.timeline().rows()[0].state,
        EvaluationLabelState::Pending
    ));
    assert_eq!(
        w.frame().sections.assessment.as_ref().unwrap().status,
        "ADVISORY"
    );
}
#[test]
fn blocked_delivery_consumer_does_not_stop_new_current_online_publications() {
    let mut w = World::new();
    let old = w.delivery(0);
    let weak = Arc::downgrade(&old.request.source);
    let retained = old.handoff.requested_bytes();
    let port: Arc<dyn AnalysisHandoffPort> = old.handoff.clone();
    let request = old.request.clone();
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let (release_tx, release_rx) = mpsc::sync_channel(1);
    let worker = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || {
            assert!(Arc::ptr_eq(port.settings(), &request.source.settings));
            ready_tx.send(()).unwrap();
            let current = release_rx.recv_timeout(Duration::from_secs(3)).unwrap();
            port.validate(&request, None, None, &current).is_err()
        })
        .unwrap();
    ready_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    let start = Instant::now();
    let first = w.current().assessed_at_us;
    for _ in 0..16 {
        w.advance(11);
        let current = w.delivery(retained);
        assert!(
            w.online_bytes() + retained + current.handoff.requested_bytes() <= ANALYSIS_TOTAL_BYTES
        );
    }
    assert!(w.current().assessed_at_us > first);
    assert!(start.elapsed() < Duration::from_secs(3));
    release_tx.send(w.context(retained)).unwrap();
    assert!(worker.join().unwrap());
    drop(old);
    assert!(weak.upgrade().is_none());
    assert_eq!(
        w.frame().sections.assessment.as_ref().unwrap().status,
        "ADVISORY"
    );
}
#[test]
fn contended_cache_with_retained_delivery_has_no_partial_commit_or_orphaned_draft() {
    let mut w = World::new();
    let old = w.delivery(0);
    let weak = Arc::downgrade(&old.request.source);
    let cache = w.cache.clone();
    let guard = cache.lock().unwrap();
    let old_root = Arc::as_ptr(guard.analysis.as_ref().unwrap());
    let fence = w.native.reader.stable_fence();
    w.advance(13);
    assert_ne!(w.native.reader.stable_fence(), fence);
    assert_eq!(Arc::as_ptr(guard.analysis.as_ref().unwrap()), old_root);
    assert!(guard.running_since_us.is_none());
    drop(guard);
    w.advance(13);
    assert!(!Arc::ptr_eq(&old.request.source, &w.current()));
    drop(old);
    assert!(weak.upgrade().is_none());
    assert!(w.cache.lock().unwrap().running_since_us.is_none());
    assert_eq!(
        w.frame().sections.assessment.as_ref().unwrap().status,
        "ADVISORY"
    );
}
