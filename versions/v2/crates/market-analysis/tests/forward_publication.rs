mod forward_common;
use forward_common::*;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;

#[test]
fn newer_context_publication_over_same_book_does_not_censor_valid_labels() {
    let f = fixture();
    let h = f.1.settings.candidate().operation_horizon_us;
    let mut e = ForwardEvaluator::new(plan(&f, 8)).unwrap();
    observe(&mut e, sample(&f, NOW, 10000., 20));
    let id = e.register_origin(None).unwrap();
    let mut s = sample(&f, NOW + 1, 10000., 20);
    let p = Arc::make_mut(&mut s.0).context.as_mut().unwrap();
    let stamp = Arc::make_mut(p.source.as_mut().unwrap());
    stamp.received_at_us = NOW;
    stamp.event_at_us = NOW;
    stamp.publication_revision = 21;
    let n = Arc::make_mut(&mut p.snapshot);
    n.latest_source_age_us = 1;
    n.fast.latest_source_age_us = 1;
    n.slow.latest_source_age_us = 1;
    e.observe(s.0, &s.1).unwrap();
    assert_eq!(e.rows()[id].state, EvaluationLabelState::Pending);
    let mut endpoint = sample(&f, NOW + h, 10010., 21);
    Arc::make_mut(
        Arc::make_mut(&mut endpoint.0)
            .context
            .as_mut()
            .unwrap()
            .source
            .as_mut()
            .unwrap(),
    )
    .publication_revision = 22;
    observe(&mut e, endpoint);
    close(e.label(id, EvaluationPhase::Fit).unwrap().return_bps, 10.);
}
#[test]
fn same_book_sequence_cannot_change_its_native_price_in_a_new_publication() {
    let f = fixture();
    let mut e = ForwardEvaluator::new(plan(&f, 8)).unwrap();
    observe(&mut e, sample(&f, NOW, 10000., 20));
    e.register_origin(None).unwrap();
    let mut s = sample(&f, NOW + 1, 10010., 20);
    Arc::make_mut(
        Arc::make_mut(&mut s.0)
            .context
            .as_mut()
            .unwrap()
            .source
            .as_mut()
            .unwrap(),
    )
    .publication_revision = 21;
    assert_eq!(
        e.observe(s.0, &s.1),
        Err(EvaluationError::Contract(InputReason::MissingProvenance))
    );
}
#[test]
fn a_publication_revision_cannot_be_reused_for_another_book_sequence() {
    let f = fixture();
    let mut e = ForwardEvaluator::new(plan(&f, 8)).unwrap();
    observe(&mut e, sample(&f, NOW, 10000., 20));
    e.register_origin(None).unwrap();
    let mut s = sample(&f, NOW + 1, 10010., 21);
    Arc::make_mut(
        Arc::make_mut(&mut s.0)
            .context
            .as_mut()
            .unwrap()
            .source
            .as_mut()
            .unwrap(),
    )
    .publication_revision = 20;
    assert_eq!(
        e.observe(s.0, &s.1),
        Err(EvaluationError::Contract(InputReason::MissingProvenance))
    );
}
