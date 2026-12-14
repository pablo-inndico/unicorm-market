mod common;
use common::*;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;

#[test]
fn one_cached_immutable_publication_contains_all_five_same_settings_results() {
    let s = settings();
    let mut owner = BookAnalyzer::new(s.clone());
    let i = input(
        s.clone(),
        &[(9995., 2.), (9900., 1.)],
        &[(10005., 1.), (10100., 1.)],
        1000,
    );
    let result = owner.assess(&i, 1000).unwrap();
    assert!(Arc::ptr_eq(&result, owner.latest_at(1000).unwrap()));
    for identity in [
        &result.identity,
        &result.profile.identity,
        &result.imbalance.identity,
        &result.structure.identity,
        &result.persistence.identity,
        &result.recovery.identity,
    ] {
        assert!(Arc::ptr_eq(&identity.settings, &s));
        assert_eq!(identity.sequence, 1000);
    }
    assert!(owner.latest_at(4_000_001).is_none());
}

#[test]
fn invalid_source_clears_cache_and_temporal_authority_but_foreign_jobs_do_not() {
    let s = settings();
    let mut owner = BookAnalyzer::new(s.clone());
    let mut i = input(
        s.clone(),
        &[(9995., 100.), (9900., 1.)],
        &[(10005., 1.), (10100., 1.)],
        1000,
    );
    let good = owner.assess(&i, 1000).unwrap();
    let old_valid = i.clone();
    let mut foreign = i.clone();
    foreign.settings = Arc::new((*s).clone());
    assert_eq!(
        owner.assess(&foreign, 101000).unwrap_err(),
        AnalysisError::ForeignSettings
    );
    assert!(Arc::ptr_eq(&good, owner.latest_at(101000).unwrap()));
    Arc::make_mut(&mut i.market).validity = v2_runtime_core::BookValidity::GapDetected;
    assert_eq!(
        owner.assess(&i, 101000).unwrap_err(),
        AnalysisError::InvalidBook
    );
    assert!(owner.latest_at(101000).is_none());
    assert_eq!(
        owner.assess(&old_valid, 151000).unwrap_err(),
        AnalysisError::OutOfOrder
    );
    let recovered = input(
        s.clone(),
        &[(9995., 100.), (9900., 1.)],
        &[(10005., 1.), (10100., 1.)],
        201000,
    );
    let result = owner.assess(&recovered, 201000).unwrap();
    assert!(result
        .persistence
        .anchors
        .iter()
        .all(|x| x.current_sampled_run_us == 0));
    assert!(result.recovery.bids.iter().all(|x| x.episode.is_none()));
}
