use super::super::super::RpiTradeState;
use super::super::RpiShellCapture;
use super::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort};
#[test]
fn actual_disabled_shell_pins_every_stored_byte_including_final_generation() {
    let s = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let owner = RpiTradeState::new(&s);
    let state = RpiShellCapture::try_from((&owner, &s, 0)).unwrap().state;
    let mut buffer = [0; RpiShellState::MAX_BYTES];
    let n = usize::try_from(EncodeRequest {
        state: &state,
        settings: &s,
        cut: 0,
        buffer: &mut buffer,
    })
    .unwrap();
    let mut expected = vec![2, 0, 0, 0];
    expected.extend(s.schema_version().to_le_bytes());
    expected.extend(s.revision().to_le_bytes());
    expected.extend(s.fingerprint().to_le_bytes());
    expected.extend([0, 0, 0]);
    expected.extend(0u64.to_le_bytes());
    assert_eq!(n, 35, "complete actual shell omitted a stored field");
    assert_eq!(&buffer[..n], expected);
}

fn item(
    s: &v2_runtime_core::SharedSettingsSnapshot,
    generation: u64,
    n: u64,
    total: f64,
) -> crate::observation_pipeline::mapper::ObservationWorkItem {
    use v2_market_observation::*;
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
    crate::observation_pipeline::mapper::ObservationWorkItem {
        point: Default::default(),
        observation: Observation::new(
            ObservationHeader::new(
                DataClass::DirectMarketEvent,
                ObservationFamily::ExecutedTrade,
                ProviderSampleIdentity::new(source, n, n * 10, n * 10 + 1).unwrap(),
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
        capture_binding: crate::observation_pipeline::open_interest_audit::CaptureBinding::unbound(
        ),
    }
}
#[test]
fn actual_reset_has_no_retired_cache_and_next_rejection_or_trade_matches() {
    use v2_market_observation::RpiReducerOutcome;
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.executed_trade_bridge = true;
    c.observation_policy.high_rate_queue_capacity = 1;
    let s = SettingsPort::new().apply(c).unwrap();
    let mut owner = RpiTradeState::new(&s);
    assert_eq!(
        owner.apply(&item(&s, 1, 1, 4.0)),
        Some(RpiReducerOutcome::Applied)
    );
    assert_eq!(
        owner.apply(&item(&s, 2, 2, -1.0)),
        Some(RpiReducerOutcome::RejectedInvalid)
    );
    let mut capture = RpiShellCapture::try_from((&owner, &s, 100)).unwrap();
    let state = capture.state.clone();
    assert!(state.latest.is_none() && state.coverage.is_none());
    assert_eq!(state.domain.unwrap().retained_samples, 0);
    let mut bytes = [0; RpiShellState::MAX_BYTES];
    assert_eq!(bytes.len(), 850);
    let n = usize::try_from(EncodeRequest {
        state: &state,
        settings: &s,
        cut: 100,
        buffer: &mut bytes,
    })
    .unwrap();
    let (parsed, allocations) =
        crate::observation_pipeline_spec::count_local_handoff_allocations(|| {
            RpiShellState::try_from(DecodeRequest {
                bytes: &bytes[..n],
                settings: &s,
                cut: 100,
            })
        });
    let parsed = parsed.unwrap();
    assert_eq!(allocations, 0);
    assert!(std::sync::Arc::ptr_eq(&parsed.settings, &s));
    let mut again = [0; RpiShellState::MAX_BYTES];
    let m = usize::try_from(EncodeRequest {
        state: &parsed,
        settings: &s,
        cut: 100,
        buffer: &mut again,
    })
    .unwrap();
    assert_eq!(&bytes[..n], &again[..m]);
    let mut restored = RpiTradeState::try_from((parsed, &s, 100, &mut capture)).unwrap();
    for input in [item(&s, 1, 3, 5.0), item(&s, 2, 4, 5.0)] {
        assert_eq!(owner.apply(&input), restored.apply(&input));
        let a = RpiShellCapture::try_from((&owner, &s, 100)).unwrap();
        let b = RpiShellCapture::try_from((&restored, &s, 100)).unwrap();
        let x = usize::try_from(EncodeRequest {
            state: &a.state,
            settings: &s,
            cut: 100,
            buffer: &mut bytes,
        })
        .unwrap();
        let y = usize::try_from(EncodeRequest {
            state: &b.state,
            settings: &s,
            cut: 100,
            buffer: &mut again,
        })
        .unwrap();
        assert_eq!(&bytes[..x], &again[..y]);
    }
}
#[test]
fn maximum_profile_header_decode_is_borrowed_and_malformed_scalars_fail() {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.executed_trade_bridge = true;
    c.observation_policy.high_rate_queue_capacity = 1;
    let small = SettingsPort::new().apply(c.clone()).unwrap();
    let owner = RpiTradeState::new(&small);
    let mut value = RpiShellCapture::try_from((&owner, &small, 100))
        .unwrap()
        .state;
    c.observation_policy.high_rate_queue_capacity = 8192;
    let s = SettingsPort::new().apply(c).unwrap();
    value.settings = s.clone();
    let h = value.domain.as_mut().unwrap();
    h.capacity = 262_144;
    h.settings_revision = s.revision();
    h.settings_fingerprint = s.fingerprint();
    // Descriptor-only profile proof. No maximum live ring/export is constructed.
    let mut bytes = [0; RpiShellState::MAX_BYTES];
    let n = usize::try_from(EncodeRequest {
        state: &value,
        settings: &s,
        cut: 100,
        buffer: &mut bytes,
    })
    .unwrap();
    let (result, allocations) =
        crate::observation_pipeline_spec::count_local_handoff_allocations(|| {
            RpiShellState::try_from(DecodeRequest {
                bytes: &bytes[..n],
                settings: &s,
                cut: 100,
            })
        });
    assert_eq!(result.unwrap().domain.unwrap().capacity, 262_144);
    assert_eq!(allocations, 0);
    for case in 0..5 {
        let mut bad = value.clone();
        let h = bad.domain.as_mut().unwrap();
        match case {
            0 => h.total_quantity = f64::NAN,
            1 => h.retained_samples = h.capacity + 1,
            2 => h.schema_version = 3,
            3 => h.overflow_until_us = 1,
            _ => h.settings_fingerprint ^= 1,
        }
        let n = put(EncodeRequest {
            state: &bad,
            settings: &s,
            cut: 100,
            buffer: &mut bytes,
        })
        .unwrap();
        assert!(
            RpiShellState::try_from(DecodeRequest {
                bytes: &bytes[..n],
                settings: &s,
                cut: 100
            })
            .is_err(),
            "bad header{case}"
        );
    }
    let n = usize::try_from(EncodeRequest {
        state: &value,
        settings: &s,
        cut: 100,
        buffer: &mut bytes,
    })
    .unwrap();
    for i in 0..n {
        assert!(
            RpiShellState::try_from(DecodeRequest {
                bytes: &bytes[..i],
                settings: &s,
                cut: 100
            })
            .is_err()
        );
    }
    bytes[n] = 0;
    assert!(
        RpiShellState::try_from(DecodeRequest {
            bytes: &bytes[..n + 1],
            settings: &s,
            cut: 100
        })
        .is_err()
    );
}
