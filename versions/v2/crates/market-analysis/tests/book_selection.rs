mod common;
use common::*;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
use v2_runtime_core::MeasurementUnit;
fn setup() -> (Arc<BookAnalysisSnapshot>, BookReadContext) {
    let s = settings();
    let i = input(
        s.clone(),
        &[(9995., 2.), (9900., 1.)],
        &[(10005., 1.), (10100., 1.)],
        1000,
    );
    let out = BookAnalyzer::new(s.clone()).assess(&i, 1000).unwrap();
    (
        out,
        BookReadContext {
            settings: s,
            source: i.market.source_state(),
            route: i.route.clone(),
            as_of_us: 1000,
        },
    )
}
fn request(kind: BookFeatureKind, required: bool) -> BookFeatureRequest {
    BookFeatureRequest {
        schema_version: 1,
        formula_version: 1,
        feature_set_version: "registered-test-fixture".into(),
        horizon_us: 600000000,
        max_age_us: 200000,
        family: kind.family(),
        fields: vec![BookField {
            kind,
            side: if kind == BookFeatureKind::Imbalance {
                BookFeatureSide::Both
            } else {
                BookFeatureSide::Bid
            },
            band: 0,
            price_ticks: None,
            unit: kind.unit(),
            required,
        }],
    }
}
#[test]
fn predictor_selects_the_same_publication_and_native_unit_without_recalculation() {
    let (s, c) = setup();
    let q = request(BookFeatureKind::DepthQuote, true);
    let selected = select_book_features(s.clone(), &q, &c).unwrap();
    assert!(Arc::ptr_eq(&selected.publication, &s));
    assert!(Arc::ptr_eq(
        &selected.publication.identity.settings,
        &c.settings
    ));
    assert_eq!(selected.values[0].value, Some(19990.));
    assert_eq!(selected.values[0].unit, MeasurementUnit::QuoteAmount);
}
#[test]
fn incompatible_units_source_clock_settings_and_horizon_are_rejected() {
    let (s, mut c) = setup();
    let mut q = request(BookFeatureKind::DepthQuote, true);
    q.fields[0].unit = MeasurementUnit::Ratio;
    assert_eq!(
        select_book_features(s.clone(), &q, &c).unwrap_err(),
        FeatureError::WrongUnit
    );
    q.fields[0].unit = MeasurementUnit::QuoteAmount;
    q.horizon_us = 1;
    assert_eq!(
        select_book_features(s.clone(), &q, &c).unwrap_err(),
        FeatureError::WrongHorizon
    );
    q.horizon_us = 600000000;
    c.settings = Arc::new((*c.settings).clone());
    assert_eq!(
        select_book_features(s.clone(), &q, &c).unwrap_err(),
        FeatureError::ForeignSettings
    );
    c.settings = s.identity.settings.clone();
    c.source.source_generation += 1;
    assert_eq!(
        select_book_features(s.clone(), &q, &c).unwrap_err(),
        FeatureError::SourceMismatch
    );
    c.source.source_generation -= 1;
    c.as_of_us = 300001;
    assert_eq!(
        select_book_features(s, &q, &c).unwrap_err(),
        FeatureError::Stale
    );
}
#[test]
fn optional_warming_is_explicit_and_required_warming_cannot_be_imputed() {
    let (s, c) = setup();
    let mut q = request(BookFeatureKind::PersistenceOccupancy, false);
    q.fields[0].price_ticks = Some(s.persistence.anchors[0].price_ticks);
    let selected = select_book_features(s.clone(), &q, &c).unwrap();
    assert!(selected.values[0].value.is_none());
    assert_eq!(selected.values[0].missing, Some(BookReason::Warming));
    q.fields[0].required = true;
    assert_eq!(
        select_book_features(s, &q, &c).unwrap_err(),
        FeatureError::RequiredMissing(BookReason::Warming)
    );
}
#[test]
fn selection_preserves_regions_windows_and_rejects_malformed_requests() {
    let (s, c) = setup();
    for kind in [
        BookFeatureKind::Imbalance,
        BookFeatureKind::ConcentrationShare,
        BookFeatureKind::GapBps,
        BookFeatureKind::RecoveryProgress,
    ] {
        let q = request(kind, false);
        let selected = select_book_features(s.clone(), &q, &c).unwrap();
        let v = &selected.values[0];
        if kind == BookFeatureKind::RecoveryProgress {
            assert!(
                matches!(v.region,FeatureRegion::FixedBand{midpoint,..} if midpoint==s.recovery.anchor_midpoint)
            );
            assert!(matches!(
                v.window,
                FeatureWindow::Episode {
                    triggered_at_us: None
                }
            ));
        } else {
            assert!(
                matches!(v.region,FeatureRegion::DistanceBand{midpoint,..} if midpoint==s.profile.midpoint)
            );
            assert_eq!(v.window, FeatureWindow::Point);
        }
    }
    let mut q = request(BookFeatureKind::DepthQuote, true);
    q.fields.push(q.fields[0]);
    assert_eq!(
        select_book_features(s.clone(), &q, &c).unwrap_err(),
        FeatureError::InvalidRequest
    );
    q.fields.pop();
    q.formula_version = 2;
    assert_eq!(
        select_book_features(s.clone(), &q, &c).unwrap_err(),
        FeatureError::UnsupportedVersion
    );
    let mut future = c.clone();
    future.as_of_us = 999;
    assert_eq!(
        select_book_features(
            s.clone(),
            &request(BookFeatureKind::DepthQuote, true),
            &future
        )
        .unwrap_err(),
        FeatureError::FutureInput
    );
    let mut mixed = (*s).clone();
    mixed.profile.identity.sequence += 1;
    assert_eq!(
        select_book_features(
            Arc::new(mixed),
            &request(BookFeatureKind::DepthQuote, true),
            &c
        )
        .unwrap_err(),
        FeatureError::SourceMismatch
    );
}
#[test]
fn exported_recovery_reference_stays_frozen_when_the_midpoint_moves() {
    let settings = settings();
    let mut analyzer = BookAnalyzer::new(settings.clone());
    let first = input(
        settings.clone(),
        &[(9995., 2.), (9900., 1.)],
        &[(10005., 1.), (10100., 1.)],
        1000,
    );
    let initial = analyzer.assess(&first, 1000).unwrap();
    let next = input(
        settings,
        &[(9996., 2.), (9900., 1.)],
        &[(10006., 1.), (10100., 1.)],
        101000,
    );
    let moved = analyzer.assess(&next, 101000).unwrap();
    assert_ne!(moved.profile.midpoint, initial.profile.midpoint);
    assert_eq!(moved.recovery.anchor_midpoint, initial.profile.midpoint);
    assert_eq!(moved.recovery.anchor.sequence, initial.identity.sequence);
}
#[test]
fn future_event_and_foreign_recovery_instrument_cannot_be_selected() {
    let (s, mut c) = setup();
    c.as_of_us = 1001;
    let mut wrong = (*s).clone();
    for id in [
        &mut wrong.identity,
        &mut wrong.profile.identity,
        &mut wrong.imbalance.identity,
        &mut wrong.structure.identity,
        &mut wrong.persistence.identity,
        &mut wrong.recovery.identity,
    ] {
        id.event_at_us = 1001;
    }
    assert_eq!(
        select_book_features(
            Arc::new(wrong),
            &request(BookFeatureKind::DepthQuote, true),
            &c
        )
        .unwrap_err(),
        FeatureError::FutureInput
    );
    let mut wrong = (*s).clone();
    wrong.recovery.anchor.instrument = "ETHUSDT".into();
    assert_eq!(
        select_book_features(
            Arc::new(wrong),
            &request(BookFeatureKind::RecoveryProgress, false),
            &c
        )
        .unwrap_err(),
        FeatureError::SourceMismatch
    );
}
