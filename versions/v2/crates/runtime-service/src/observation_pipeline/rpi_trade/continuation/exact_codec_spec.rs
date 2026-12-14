use super::super::super::RpiTradeState;
use super::super::RpiShellCapture;
use super::*;
use v2_market_observation::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

#[test]
fn schema2_layout_reports_fixed_metadata_growth_and_keeps_the_frame_budget() {
    println!(
        "RPI_SCHEMA2_LAYOUT=header_bytes={};state_bytes={};capture_bytes={};wire_bound_bytes={}",
        std::mem::size_of::<RpiContinuationHeader>(),
        std::mem::size_of::<RpiShellState>(),
        std::mem::size_of::<RpiShellCapture>(),
        RpiShellState::MAX_BYTES
    );
    assert!(std::mem::size_of::<RpiContinuationHeader>() < 1024);
    assert!(std::mem::size_of::<RpiShellState>() < 1024);
}

#[test]
fn schema2_codec_preserves_distinct_aggregate_words_and_the_complete_settings_arc() {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.high_rate_queue_capacity = 2;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    let mut owner = RpiTradeState::new(&settings);
    for (index, exponent) in (1_u64..=1985).step_by(64).chain([2046]).enumerate() {
        let n = index as u64 + 1;
        let q = f64::from_bits(exponent << 52);
        let source = SourceIdentity::new(
            VenueId::Binance,
            MarketFamily::UsdM,
            PairIdentity::new("BTCUSDT").unwrap(),
            SourceRoute::FuturesPublicTrade,
            IdentityProvenance::PayloadVerified,
            1,
            settings.revision(),
            settings.fingerprint(),
        );
        let work = crate::observation_pipeline::mapper::ObservationWorkItem {
            point: Default::default(),
            observation: Observation::new(
                ObservationHeader::new(
                    DataClass::DirectMarketEvent,
                    ObservationFamily::ExecutedTrade,
                    ProviderSampleIdentity::new(source, n, n, n).unwrap(),
                    [],
                ),
                ObservationPayload::ExecutedTradeRpi {
                    side: TradeSide::Buy,
                    buyer_is_maker: false,
                    price: 100.0,
                    total_quantity: q,
                    non_rpi_quantity: Some(q / 2.0),
                },
            ),
            settings: settings.clone(),
            admitted_at_us: 0,
            capture_binding:
                crate::observation_pipeline::open_interest_audit::CaptureBinding::unbound(),
        };
        assert_eq!(owner.apply(&work), Some(RpiReducerOutcome::Applied));
    }
    let capture = RpiShellCapture::try_from((&owner, &settings, 100)).unwrap();
    let state = capture.state;
    let header = state.domain.unwrap();
    assert_ne!(header.total_words, header.rpi_words);
    assert_eq!(header.schema_version, 2);
    assert_eq!(state.schema_version, 2);
    let mut buffer = [0; RpiShellState::MAX_BYTES];
    let n = usize::try_from(EncodeRequest {
        state: &state,
        settings: &settings,
        cut: 100,
        buffer: &mut buffer,
    })
    .unwrap();
    let parsed = RpiShellState::try_from(DecodeRequest {
        bytes: &buffer[..n],
        settings: &settings,
        cut: 100,
    })
    .unwrap();
    assert!(std::sync::Arc::ptr_eq(&parsed.settings, &settings));
    assert_eq!(parsed, state);
    assert_eq!(parsed.domain.unwrap().total_words, header.total_words);
    assert_eq!(parsed.domain.unwrap().rpi_words, header.rpi_words);
    let mut again = [0; RpiShellState::MAX_BYTES];
    let m = usize::try_from(EncodeRequest {
        state: &parsed,
        settings: &settings,
        cut: 100,
        buffer: &mut again,
    })
    .unwrap();
    assert_eq!(&buffer[..n], &again[..m]);
    let mut bad = state;
    bad.domain.as_mut().unwrap().total_quantity = 0.0;
    assert!(
        usize::try_from(EncodeRequest {
            state: &bad,
            settings: &settings,
            cut: 100,
            buffer: &mut again
        })
        .is_err()
    );
}

fn cached_owner(quantities: &[f64]) -> (v2_runtime_core::SharedSettingsSnapshot, RpiTradeState) {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.executed_trade_bridge = true;
    c.observation_policy.high_rate_queue_capacity = 2;
    let s = SettingsPort::new().apply(c).unwrap();
    let mut r = RpiExecutedReducer::new(cut_window(&s), 64).unwrap();
    for (i, q) in quantities.iter().copied().enumerate() {
        r.apply(RpiExecutedTrade {
            sequence: i as u64 + 1,
            receive_time_us: i as u64 + 1,
            total_quantity: q,
            non_rpi_quantity: Some(q / 2.0),
        });
    }
    let snap = r.snapshot();
    let owner = RpiTradeState {
        facts: crate::observation_pipeline::rpi_trade::facts::TradeFacts::new(&s),
        settings: s.clone(),
        latest_fact: None,
        restored_currency_unknown: true,
        recording_ordinal: None,
        reducer: Some(r),
        latest: Some([snap.quantity, snap.share]),
        coverage: Some(FamilyCoverage {
            retained_samples: snap.retained_samples,
            complete_samples: snap.non_rpi_covered_samples,
        }),
        generation: 1,
    };
    (s, owner)
}
fn cut_window(s: &v2_runtime_core::SharedSettingsSnapshot) -> u64 {
    s.candidate().operation_profile().policy.fast_window_us
}
fn rejects_inconsistent_cache(
    state: RpiShellState,
    s: &v2_runtime_core::SharedSettingsSnapshot,
    rows: &[RpiContinuationRow],
) {
    let mut buffer = [0; RpiShellState::MAX_BYTES];
    let encode_rejects = usize::try_from(EncodeRequest {
        state: &state,
        settings: s,
        cut: 100,
        buffer: &mut buffer,
    })
    .is_err();
    // Raw scalar writing intentionally bypasses semantic validation.
    let n = put(EncodeRequest {
        state: &state,
        settings: s,
        cut: 100,
        buffer: &mut buffer,
    })
    .unwrap();
    let decode_rejects = RpiShellState::try_from(DecodeRequest {
        bytes: &buffer[..n],
        settings: s,
        cut: 100,
    })
    .is_err();
    let restore_rejects =
        RpiTradeState::try_from((state, s, 100, rows.iter().copied().map(Ok))).is_err();
    assert_eq!([encode_rejects, decode_rejects, restore_rejects], [true; 3]);
}

#[test]
fn numeric_invalid_domain_cannot_retain_authoritative_cached_metrics() {
    let (s, owner) = cached_owner(&[2.0]);
    let mut capture = RpiShellCapture::try_from((&owner, &s, 100)).unwrap();
    let mut state = capture.state.clone();
    let rows = capture
        .by_ref()
        .collect::<std::result::Result<Vec<_>, _>>()
        .unwrap();
    state.domain.as_mut().unwrap().arithmetic_invalid = true;
    rejects_inconsistent_cache(state, &s, &rows);
}

#[test]
fn retained_gap_cannot_retain_authoritative_cached_metrics() {
    let (s, owner) = cached_owner(&[2.0]);
    let mut capture = RpiShellCapture::try_from((&owner, &s, 100)).unwrap();
    let mut state = capture.state.clone();
    let rows = capture
        .by_ref()
        .collect::<std::result::Result<Vec<_>, _>>()
        .unwrap();
    let h = state.domain.as_mut().unwrap();
    h.arithmetic_gaps = 1;
    h.covered_non_rpi = 0;
    state.coverage.as_mut().unwrap().complete_samples = 0;
    rejects_inconsistent_cache(state, &s, &rows);
}

#[test]
fn nonempty_cache_values_time_and_coverage_are_bound_to_the_domain() {
    let (s, owner) = cached_owner(&[2.0]);
    let mut capture = RpiShellCapture::try_from((&owner, &s, 100)).unwrap();
    let state = capture.state.clone();
    let rows = capture
        .by_ref()
        .collect::<std::result::Result<Vec<_>, _>>()
        .unwrap();
    for kind in 0..4 {
        let mut bad = state.clone();
        match kind {
            0 => bad.latest.as_mut().unwrap()[0].value = Some(0.75),
            1 => bad.latest.as_mut().unwrap()[1].value = Some(0.25),
            2 => {
                for m in bad.latest.as_mut().unwrap() {
                    m.observed_at_us += 1;
                }
            }
            _ => bad.coverage.as_mut().unwrap().complete_samples = 0,
        }
        rejects_inconsistent_cache(bad, &s, &rows);
    }
}

#[test]
fn coherent_invalid_gap_stale_and_zero_cache_states_round_trip_without_promotion() {
    for kind in 0..5 {
        let quantities: &[f64] = match kind {
            1 => &[f64::MAX, f64::MAX],
            4 => &[0.0],
            _ => &[2.0],
        };
        let (s, owner) = cached_owner(quantities);
        let mut capture = RpiShellCapture::try_from((&owner, &s, 100)).unwrap();
        let mut state = capture.state.clone();
        if kind == 0 || kind == 3 {
            state.domain.as_mut().unwrap().arithmetic_invalid = true;
            for m in state.latest.as_mut().unwrap() {
                m.value = None;
                m.availability = ObservationAvailability::Partial;
                m.limitations.insert(LimitationCode::ArithmeticOverflow);
            }
        }
        if kind == 2 || kind == 3 {
            for m in state.latest.as_mut().unwrap() {
                m.availability = ObservationAvailability::Stale;
                m.limitations.insert(LimitationCode::StaleInput);
            }
        }
        let mut bytes = [0; RpiShellState::MAX_BYTES];
        let n = usize::try_from(EncodeRequest {
            state: &state,
            settings: &s,
            cut: 100,
            buffer: &mut bytes,
        })
        .unwrap();
        let decoded = RpiShellState::try_from(DecodeRequest {
            bytes: &bytes[..n],
            settings: &s,
            cut: 100,
        })
        .unwrap();
        assert_eq!(decoded, state);
        let restored = RpiTradeState::try_from((decoded, &s, 100, &mut capture)).unwrap();
        assert_eq!(restored.metrics(), state.latest.as_ref().unwrap());
        assert_eq!(restored.coverage(), state.coverage);
        if kind == 0 || kind == 1 || kind == 3 {
            assert!(restored.metrics().iter().all(|m| m.value.is_none()));
        }
    }
}
