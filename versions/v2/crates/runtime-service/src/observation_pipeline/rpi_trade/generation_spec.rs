use super::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

fn settings() -> SharedSettingsSnapshot {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.executed_trade_bridge = true;
    c.observation_policy.high_rate_queue_capacity = 1;
    SettingsPort::new().apply(c).unwrap()
}

fn item(
    s: &SharedSettingsSnapshot,
    generation: u64,
    sequence: u64,
    total: f64,
) -> ObservationWorkItem {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::FuturesPublicTrade,
        IdentityProvenance::PayloadVerified,
        generation,
        s.revision(),
        s.fingerprint(),
    );
    let sample =
        ProviderSampleIdentity::new(source, sequence, sequence * 10, sequence * 10 + 1).unwrap();
    ObservationWorkItem {
        point: Default::default(),
        observation: Observation::new(
            ObservationHeader::new(
                DataClass::DirectMarketEvent,
                ObservationFamily::ExecutedTrade,
                sample,
                [],
            ),
            ObservationPayload::ExecutedTradeRpi {
                side: TradeSide::Buy,
                buyer_is_maker: false,
                price: 100.0,
                total_quantity: total,
                non_rpi_quantity: Some(3.0),
            },
        ),
        settings: s.clone(),
        admitted_at_us: 0,
        capture_binding: CaptureBinding::unbound(),
    }
}

#[test]
fn rejected_first_new_generation_trade_removes_retired_metrics_and_coverage() {
    let s = settings();
    let mut owner = RpiTradeState::new(&s);
    assert_eq!(
        owner.apply(&item(&s, 1, 1, 9.0)),
        Some(RpiReducerOutcome::Applied)
    );
    assert_eq!(owner.metrics()[0].value, Some(6.0));
    assert_eq!(
        owner.apply(&item(&s, 2, 2, -1.0)),
        Some(RpiReducerOutcome::RejectedInvalid)
    );
    assert!(
        owner.metrics().is_empty(),
        "a rejected new generation cannot expose the retired cache"
    );
    assert_eq!(owner.coverage(), None);
    assert_eq!(owner.generation, 2);
    let state = continuation::RpiShellCapture::try_from((&owner, &s, 100)).unwrap();
    assert!(std::sync::Arc::ptr_eq(&state.state.settings, &s));
    assert_eq!(state.state.latest, None);
    assert_eq!(state.state.coverage, None);
    assert_eq!(state.state.domain.unwrap().retained_samples, 0);
}

#[test]
fn valid_successor_after_new_generation_rejection_contains_only_new_generation_quantity() {
    let s = settings();
    let mut owner = RpiTradeState::new(&s);
    let _ = owner.apply(&item(&s, 1, 1, 9.0));
    let _ = owner.apply(&item(&s, 2, 2, -1.0));
    assert_eq!(
        owner.apply(&item(&s, 2, 3, 4.0)),
        Some(RpiReducerOutcome::Applied)
    );
    assert_eq!(owner.metrics()[0].value, Some(1.0));
    assert_eq!(owner.metrics()[1].value, Some(0.25));
    assert_eq!(
        owner.coverage(),
        Some(FamilyCoverage {
            retained_samples: 1,
            complete_samples: 1
        })
    );
}

#[test]
fn same_generation_invalid_and_retired_generation_rows_preserve_the_current_cache() {
    let s = settings();
    let mut owner = RpiTradeState::new(&s);
    let _ = owner.apply(&item(&s, 2, 1, 4.0));
    let metrics = owner.metrics().to_vec();
    let coverage = owner.coverage();
    for (generation, expected) in [
        (2, RpiReducerOutcome::RejectedInvalid),
        (1, RpiReducerOutcome::RejectedGeneration),
    ] {
        assert_eq!(owner.apply(&item(&s, generation, 2, -1.0)), Some(expected));
        assert_eq!(owner.metrics(), metrics);
        assert_eq!(owner.coverage(), coverage);
    }
}

#[test]
fn legacy_missing_provider_cache_is_inspectable_but_cannot_forge_complete_coverage() {
    use continuation::RpiShellCapture;
    let s = settings();
    for reset in [false, true] {
        let mut owner = RpiTradeState::new(&s);
        assert_eq!(
            owner.apply(&item(&s, 0, 1, 4.0)),
            Some(RpiReducerOutcome::Applied)
        );
        let mut missing = item(&s, 0, 2, 4.0);
        if let ObservationPayload::ExecutedTradeRpi {
            non_rpi_quantity, ..
        } = &mut missing.observation.payload
        {
            *non_rpi_quantity = None;
        }
        assert_eq!(owner.apply(&missing), Some(RpiReducerOutcome::Applied));
        let (latest, coverage) = (owner.latest, owner.coverage);
        if reset {
            assert_eq!(
                owner.apply(&item(&s, 1, 3, -1.0)),
                Some(RpiReducerOutcome::RejectedInvalid)
            );
            assert!(owner.metrics().is_empty() && owner.coverage().is_none());
            // Inspect an old-writer state separately from the corrected live producer.
            let mut legacy = RpiShellCapture::try_from((&owner, &s, 100)).unwrap();
            legacy.state.latest = latest;
            legacy.state.coverage = coverage;
            owner = RpiTradeState::try_from((legacy, &s, 100)).unwrap();
        }
        assert_eq!(owner.latest, latest);
        assert_eq!(owner.coverage, coverage);
        assert!(
            owner.metrics()[0]
                .limitations
                .contains(LimitationCode::MissingNonRpiQuantity)
        );
        let capture = RpiShellCapture::try_from((&owner, &s, 100)).unwrap();
        assert!(std::sync::Arc::ptr_eq(&capture.state.settings, &s));
        let restored = RpiTradeState::try_from((capture, &s, 100)).unwrap();
        assert_eq!(owner.metrics(), restored.metrics());
        assert_eq!(owner.coverage(), restored.coverage());
        let restored_capture = RpiShellCapture::try_from((&restored, &s, 100)).unwrap();
        assert!(std::sync::Arc::ptr_eq(&restored_capture.state.settings, &s));
        let mut capture = RpiShellCapture::try_from((&owner, &s, 100)).unwrap();
        let mut bad = capture.state.clone();
        let coverage = bad.coverage.as_mut().unwrap();
        coverage.complete_samples = coverage.retained_samples;
        assert!(
            RpiTradeState::try_from((bad, &s, 100, &mut capture)).is_err(),
            "missing-provider cached coverage cannot be complete, reset={reset}"
        );
    }
}
