mod common;
use common::*;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;

fn profile(s: v2_runtime_core::SharedSettingsSnapshot) -> DepthProfile {
    let i = input(
        s.clone(),
        &[(9995., 1.), (9900., 1.)],
        &[(10005., 1.), (10100., 1.)],
        1000,
    );
    BookProfile::new(s.clone())
        .calculate(&i.admit(&s, 1000).unwrap())
        .unwrap()
}
#[test]
fn compares_complete_regions_and_never_imputes_an_empty_denominator() {
    let s = settings();
    let mut p = profile(s.clone());
    let c = BookImbalance::new(s.clone());
    assert!(Arc::ptr_eq(c.settings(), &s));
    for (bid, ask, expected) in [
        (300., 100., Some(0.5)),
        (100., 300., Some(-0.5)),
        (0., 100., Some(-1.)),
        (100., 0., Some(1.)),
        (0., 0., None),
    ] {
        p.bids[0].depth = Reading::Value(bid);
        p.asks[0].depth = Reading::Value(ask);
        let value = c.calculate(&p).unwrap();
        if let Some(expected) = expected {
            close(value.bands[0].value().unwrap(), expected);
        } else {
            assert!(value.bands[0].value().is_none());
        }
        if expected.is_none() {
            assert_eq!(
                value.bands[0],
                Reading::Unavailable(BookReason::EmptyRegion)
            );
        }
    }
}
#[test]
fn isolates_far_absence_preserves_cumulative_meaning_and_rejects_foreign_settings() {
    let s = settings();
    let mut p = profile(s.clone());
    p.asks[2].depth = Reading::Unavailable(BookReason::UnsupportedRegion);
    let c = BookImbalance::new(s.clone());
    let result = c.calculate(&p).unwrap();
    assert!(result.bands[0].value().is_some());
    assert_eq!(
        result.bands[2],
        Reading::Unavailable(BookReason::UnsupportedRegion)
    );
    assert!(Arc::ptr_eq(&result.identity.settings, &s));
    p.identity.settings = Arc::new((*s).clone());
    assert_eq!(c.calculate(&p).unwrap_err(), AnalysisError::ForeignSettings);
}
