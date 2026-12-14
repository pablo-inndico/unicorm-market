use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_runtime_core::*;

fn settings() -> SharedSettingsSnapshot {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.book_analysis.enabled = true;
    SettingsPort::new().apply(c).unwrap()
}

fn input(settings: SharedSettingsSnapshot) -> BookInput {
    let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L5);
    book.apply_snapshot(
        1,
        vec![BookLevel {
            price: 9995.,
            quantity: 2.,
        }],
        vec![BookLevel {
            price: 10005.,
            quantity: 2.,
        }],
        1000,
    );
    BookInput {
        schema_version: 1,
        settings,
        market: Arc::new(book.snapshot()),
        route: "fixture-normal".into(),
        revision: 1,
        published_at_us: 1001,
    }
}

#[test]
fn admits_actual_full_arc_and_keeps_immutable_deep_arrays() {
    let settings = settings();
    let input = input(settings.clone());
    let frame = input.admit(&settings, 1002).unwrap();
    assert!(Arc::ptr_eq(frame.settings(), &settings));
    assert!(std::ptr::eq(frame.market(), input.market.as_ref()));
    assert_eq!(frame.midpoint(), 10000.);
}

#[test]
fn equal_but_foreign_settings_is_not_the_applied_object() {
    let s = settings();
    let foreign = Arc::new((*s).clone());
    assert_eq!(s, foreign);
    assert_eq!(
        input(foreign).admit(&s, 1002).unwrap_err(),
        AnalysisError::ForeignSettings
    );
}

#[test]
fn rejects_bad_clocks_schema_scope_and_explicit_invalidity() {
    let s = settings();
    let mut i = input(s.clone());
    assert_eq!(i.admit(&s, 1000).unwrap_err(), AnalysisError::FutureInput);
    assert_eq!(i.admit(&s, 4_000_001).unwrap_err(), AnalysisError::Stale);
    i.schema_version = 2;
    assert_eq!(
        i.admit(&s, 1002).unwrap_err(),
        AnalysisError::UnsupportedSchema
    );
    i.schema_version = 1;
    Arc::make_mut(&mut i.market).validity = BookValidity::GapDetected;
    assert_eq!(i.admit(&s, 1002).unwrap_err(), AnalysisError::InvalidBook);
    Arc::make_mut(&mut i.market).validity = BookValidity::Valid;
    Arc::make_mut(&mut i.market).symbol = "ETHUSDT".into();
    assert_eq!(
        i.admit(&s, 1002).unwrap_err(),
        AnalysisError::InvalidIdentity
    );
}
