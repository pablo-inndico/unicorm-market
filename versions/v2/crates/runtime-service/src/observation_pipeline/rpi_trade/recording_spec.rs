use super::*;
use v2_market_dataset::RecordedRpiOutcome;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

fn item(s: &SharedSettingsSnapshot, generation: u64, sequence: u64) -> ObservationWorkItem {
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
    ObservationWorkItem {
        point: Default::default(),
        settings: s.clone(),
        admitted_at_us: 0,
        capture_binding: CaptureBinding::unbound(),
        observation: Observation::new(
            ObservationHeader::new(
                DataClass::DirectMarketEvent,
                ObservationFamily::ExecutedTrade,
                ProviderSampleIdentity::new(source, sequence, sequence * 10, sequence * 10 + 1)
                    .unwrap(),
                [],
            ),
            ObservationPayload::ExecutedTradeRpi {
                side: TradeSide::Buy,
                buyer_is_maker: false,
                price: 100.0,
                total_quantity: 4.0,
                non_rpi_quantity: Some(3.0),
            },
        ),
    }
}
fn settings() -> SharedSettingsSnapshot {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.executed_trade_bridge = true;
    c.observation_policy.high_rate_queue_capacity = 1;
    assert!(!c.observation_policy.companion_recording_enabled);
    SettingsPort::new().apply(c).unwrap()
}

#[test]
fn material_ordinal_advances_with_recording_off_and_rejections_do_not_advance_it() {
    let s = settings();
    let mut state = RpiTradeState::new(&s);
    for sequence in [1, 2] {
        let outcome = state.apply(&item(&s, 7, sequence)).unwrap();
        let context = state
            .record_context(outcome)
            .expect("successful application has actual policy");
        assert_eq!(context.application_ordinal, Some(sequence));
        assert_eq!(context.capacity, 32);
        assert_eq!(
            context.window_us,
            s.operation_profile().policy.fast_window_us
        );
        assert_eq!(
            context.quantity_formula,
            state.metrics()[0].identity.formula
        );
        assert_eq!(context.share_formula, state.metrics()[1].identity.formula);
        assert_eq!(context.outcome, RecordedRpiOutcome::Applied);
    }
    let rejected = state.apply(&item(&s, 7, 2)).unwrap();
    assert_eq!(rejected, RpiReducerOutcome::RejectedOrder);
    assert_eq!(state.record_context(rejected), None);
    let outcome = state.apply(&item(&s, 7, 3)).unwrap();
    assert_eq!(
        state.record_context(outcome).unwrap().application_ordinal,
        Some(3)
    );
}

#[test]
fn legacy_restore_keeps_ordinal_unknown_until_a_real_generation_reset() {
    let s = settings();
    let mut state = RpiTradeState::new(&s);
    state.apply(&item(&s, 7, 1));
    let capture = continuation::RpiShellCapture::try_from((&state, &s, 100)).unwrap();
    let mut restored = RpiTradeState::try_from((capture, &s, 100)).unwrap();
    let outcome = restored.apply(&item(&s, 7, 2)).unwrap();
    let context = restored.record_context(outcome).unwrap();
    assert_eq!(context.application_ordinal, None);
    assert_eq!(restored.metrics()[0].value, Some(2.0));
    let outcome = restored.apply(&item(&s, 8, 3)).unwrap();
    assert_eq!(
        restored
            .record_context(outcome)
            .unwrap()
            .application_ordinal,
        Some(1)
    );
    assert_eq!(restored.metrics()[0].value, Some(1.0));
}
