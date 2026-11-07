use super::{super::*, *};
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
    ObservationWorkItem {
        observation: Observation::new(
            ObservationHeader::new(
                DataClass::DirectMarketEvent,
                ObservationFamily::ExecutedTrade,
                ProviderSampleIdentity::new(
                    source,
                    sequence,
                    sequence.saturating_mul(10),
                    sequence.saturating_mul(10).saturating_add(1),
                )
                .unwrap(),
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
fn reset_before_rejection_retains_independent_cache_and_next_generation_behavior() {
    let s = settings();
    let mut original = RpiTradeState::new(&s);
    assert_eq!(
        original.apply(&item(&s, 1, 1, 4.0)),
        Some(RpiReducerOutcome::Applied)
    );
    let previous = original.latest;
    assert_eq!(
        original.apply(&item(&s, 2, 2, -1.0)),
        Some(RpiReducerOutcome::RejectedInvalid)
    );
    assert_eq!(original.latest, previous);
    let mut capture = RpiShellCapture::try_from((&original, &s, 100)).unwrap();
    assert!(std::sync::Arc::ptr_eq(&capture.state.settings, &s));
    assert_eq!(capture.state.domain.unwrap().retained_samples, 0);
    let mut restored =
        RpiTradeState::try_from((capture.state.clone(), &s, 100, &mut capture)).unwrap();
    assert_eq!(
        restored.metrics(),
        original.metrics(),
        "a reset core must not erase the older shell cache"
    );
    assert_eq!(restored.coverage(), original.coverage());
    for next in [item(&s, 1, 3, 4.0), item(&s, 2, 4, 5.0)] {
        assert_eq!(original.apply(&next), restored.apply(&next));
        assert_eq!(restored.latest, original.latest);
        assert_eq!(restored.coverage(), original.coverage());
    }
}

fn populated(s: &SharedSettingsSnapshot) -> RpiTradeState {
    let mut r = RpiTradeState::new(s);
    assert_eq!(
        r.apply(&item(s, 0, 1, 4.0)),
        Some(RpiReducerOutcome::Applied)
    );
    r
}
fn restore(r: &RpiTradeState, s: &SharedSettingsSnapshot, cut: u64) -> RpiTradeState {
    let c = RpiShellCapture::try_from((r, s, cut)).unwrap();
    RpiTradeState::try_from((c, s, cut)).unwrap()
}
fn exact(a: &RpiTradeState, b: &RpiTradeState, s: &SharedSettingsSnapshot, cut: u64) {
    let mut x = RpiShellCapture::try_from((a, s, cut)).unwrap();
    let mut y = RpiShellCapture::try_from((b, s, cut)).unwrap();
    assert_eq!(x.state, y.state);
    for (x, y) in a.metrics().iter().zip(b.metrics()) {
        assert_eq!(x.value.map(f64::to_bits), y.value.map(f64::to_bits));
    }
    if let (Some(x), Some(y)) = (x.state.domain, y.state.domain) {
        assert_eq!(x.total_quantity.to_bits(), y.total_quantity.to_bits());
        assert_eq!(x.rpi_quantity.to_bits(), y.rpi_quantity.to_bits());
    }
    loop {
        let a = x.next();
        let b = y.next();
        assert_eq!(a, b);
        match (a, b) {
            (Some(Ok(a)), Some(Ok(b))) => {
                assert_eq!(a.total_quantity.to_bits(), b.total_quantity.to_bits());
                assert_eq!(
                    a.rpi_quantity.map(f64::to_bits),
                    b.rpi_quantity.map(f64::to_bits)
                );
            }
            (None, None) => break,
            other => panic!("unexpected stream result: {other:?}"),
        }
    }
}

#[test]
fn incoherent_cache_availability_or_limitations_are_not_restorable() {
    let s = settings();
    let r = populated(&s);
    let c = RpiShellCapture::try_from((&r, &s, 100)).unwrap();
    type Mutate = fn(&mut [MetricSnapshot; 2]);
    for mutate in [
        |p: &mut [MetricSnapshot; 2]| p[0].availability = ObservationAvailability::Warming,
        |p| p[1].availability = ObservationAvailability::Stale,
        |p| p[0].limitations.insert(LimitationCode::StaleInput),
        |p| {
            p[1].limitations
                .insert(LimitationCode::PayloadIdentityMissing)
        },
        |p| p[1].value = None,
        |p| p[0].value = None,
    ] as [Mutate; 6]
    {
        let mut bad = c.state.clone();
        mutate(bad.latest.as_mut().unwrap());
        assert!(
            RpiTradeState::try_from((bad, &s, 100, [c.cursor.as_ref().unwrap().read(0)])).is_err()
        );
    }
}

#[test]
fn nonempty_domain_cannot_hide_both_published_cache_and_coverage() {
    let s = settings();
    let r = populated(&s);
    let c = RpiShellCapture::try_from((&r, &s, 100)).unwrap();
    let mut bad = c.state.clone();
    bad.latest = None;
    bad.coverage = None;
    assert!(
        RpiTradeState::try_from((bad, &s, 100, [c.cursor.as_ref().unwrap().read(0)])).is_err(),
        "a completed applied row always publishes cache and coverage"
    );
}

#[test]
fn missing_provider_cache_requires_incomplete_cached_coverage_even_after_reset() {
    let s = settings();
    for reset in [false, true] {
        let mut r = populated(&s);
        let mut missing = item(&s, 0, 2, 4.0);
        if let ObservationPayload::ExecutedTradeRpi {
            non_rpi_quantity, ..
        } = &mut missing.observation.payload
        {
            *non_rpi_quantity = None;
        }
        assert_eq!(r.apply(&missing), Some(RpiReducerOutcome::Applied));
        if reset {
            assert_eq!(
                r.apply(&item(&s, 1, 3, -1.0)),
                Some(RpiReducerOutcome::RejectedInvalid)
            );
        }
        assert!(
            r.metrics()[0]
                .limitations
                .contains(LimitationCode::MissingNonRpiQuantity)
        );
        exact(&r, &restore(&r, &s, 100), &s, 100);
        let mut c = RpiShellCapture::try_from((&r, &s, 100)).unwrap();
        let mut bad = c.state.clone();
        let coverage = bad.coverage.as_mut().unwrap();
        coverage.complete_samples = coverage.retained_samples;
        assert!(
            RpiTradeState::try_from((bad, &s, 100, &mut c)).is_err(),
            "missing-provider cached coverage cannot be complete, reset={reset}"
        );
    }
}

#[test]
fn terminal_reset_cancel_and_owner_drop_reject_even_after_last_row_or_empty_stream() {
    for empty in [true, false] {
        for action in 0..3 {
            let s = settings();
            let mut owner = Some(if empty {
                RpiTradeState::new(&s)
            } else {
                populated(&s)
            });
            let mut c = RpiShellCapture::try_from((owner.as_ref().unwrap(), &s, 100)).unwrap();
            let state = c.state.clone();
            let prefix: Vec<_> = (0..state.domain.unwrap().retained_samples)
                .map(|_| c.next().unwrap())
                .collect();
            let expected = match action {
                0 => {
                    owner.as_mut().unwrap().reducer.as_mut().unwrap().reset();
                    RpiContinuationError::Reset
                }
                1 => {
                    c.cursor.as_ref().unwrap().cancel();
                    RpiContinuationError::Cancelled
                }
                _ => {
                    drop(owner.take());
                    RpiContinuationError::OwnerGone
                }
            };
            let result =
                RpiTradeState::try_from((state, &s, 100, prefix.into_iter().chain(&mut c)));
            assert!(
                matches!(result, Err(ShellStateError::Rpi(e)) if e == expected),
                "empty={empty}, action={action}"
            );
            assert_eq!(c.next(), None);
            assert_eq!(c.next(), None);
        }
    }
}

#[test]
fn restore_rejects_missing_excess_malformed_and_late_error_rows_transactionally() {
    let s = settings();
    let r = populated(&s);
    let c = RpiShellCapture::try_from((&r, &s, 100)).unwrap();
    let row = c.cursor.as_ref().unwrap().read(0).unwrap();
    for rows in [
        vec![],
        vec![Ok(row), Ok(row)],
        vec![Ok(row), Err(RpiContinuationError::Cancelled)],
        vec![Ok(RpiContinuationRow {
            total_quantity: f64::NAN,
            ..row
        })],
        vec![Err(RpiContinuationError::Reset)],
    ] {
        assert!(RpiTradeState::try_from((c.state.clone(), &s, 100, rows)).is_err());
    }
    exact(&r, &restore(&r, &s, 100), &s, 100);
}

#[test]
fn malformed_fixed_metadata_is_rejected_before_consuming_a_row() {
    let s = settings();
    let r = populated(&s);
    let c = RpiShellCapture::try_from((&r, &s, 100)).unwrap();
    type Mutate = fn(&mut RpiShellState);
    for mutate in [
        |h: &mut RpiShellState| h.schema_version += 1,
        |h| h.domain = None,
        |h| h.coverage = None,
        |h| h.coverage.as_mut().unwrap().complete_samples = 33,
        |h| h.domain.as_mut().unwrap().settings_revision += 1,
        |h| h.domain.as_mut().unwrap().capacity += 1,
        |h| h.latest.as_mut().unwrap()[1].observed_at_us += 1,
        |h| h.latest.as_mut().unwrap()[1].identity.window_us += 1,
        |h| h.latest.as_mut().unwrap()[1].value = Some(1.1),
        |h| h.latest.as_mut().unwrap()[0].value = Some(f64::INFINITY),
        |h| {
            h.latest.as_mut().unwrap()[0].limitations =
                v2_market_observation::LimitationSet::from_bits(1 << 63)
        },
    ] as [Mutate; 11]
    {
        let mut bad = c.state.clone();
        mutate(&mut bad);
        let unread =
            std::iter::once_with(|| -> Result<RpiContinuationRow, RpiContinuationError> {
                panic!("metadata must fail before reading rows")
            });
        assert!(RpiTradeState::try_from((bad, &s, 100, unread)).is_err());
    }
    assert!(RpiTradeState::try_from((c.state.clone(), &s, 10, std::iter::empty())).is_err());
    let mut changed = s.candidate().clone();
    changed.observation_policy.reference_queue_capacity += 1;
    let changed = SettingsPort::new().apply(changed).unwrap();
    assert!(RpiTradeState::try_from((c.state.clone(), &changed, 100, std::iter::empty())).is_err());
}

#[test]
fn disabled_empty_scope_is_preserved_but_cannot_accept_hidden_rows_or_cache() {
    let s = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let r = RpiTradeState::new(&s);
    exact(&r, &restore(&r, &s, 100), &s, 100);
    let c = RpiShellCapture::try_from((&r, &s, 100)).unwrap();
    assert!(c.state.domain.is_none());
    let mut bad = c.state.clone();
    bad.generation = 1;
    assert!(RpiTradeState::try_from((bad, &s, 100, std::iter::empty())).is_err());
    assert!(
        RpiTradeState::try_from((c.state, &s, 100, [Err(RpiContinuationError::Cancelled)]))
            .is_err()
    );
}

#[test]
fn generation_zero_stale_partial_overflow_capacity_and_next_expiry_match_exactly() {
    let s = settings();
    let mut r = populated(&s);
    assert_eq!(r.generation, 0);
    r.refresh_stale(100, 1);
    let mut restored = restore(&r, &s, 100);
    exact(&r, &restored, &s, 100);
    for n in 2..=36 {
        let mut next = item(&s, 0, n, 4.0);
        if n % 3 == 0 {
            if let ObservationPayload::ExecutedTradeRpi {
                non_rpi_quantity, ..
            } = &mut next.observation.payload
            {
                *non_rpi_quantity = None;
            }
        }
        assert_eq!(r.apply(&next), restored.apply(&next));
        exact(&r, &restored, &s, 1000);
    }
    assert!(
        r.metrics()[0]
            .limitations
            .contains(LimitationCode::ReducerCapacityLoss)
    );
    let window = s.candidate().operation_profile().policy.fast_window_us;
    for (n, total) in [(37, f64::MAX), (38, f64::MAX), (window, 4.0)] {
        let next = item(&s, 0, n, total);
        assert_eq!(r.apply(&next), restored.apply(&next));
        let cut = next.observation.header.sample.receive_time_us;
        exact(&r, &restored, &s, cut);
        restored = restore(&r, &s, cut);
    }
}

#[test]
fn actual_signed_zero_row_and_max_generation_watermarks_survive_without_normalization() {
    let s = settings();
    let mut r = RpiTradeState::new(&s);
    let mut zero = item(&s, u64::MAX, 1, -0.0);
    if let ObservationPayload::ExecutedTradeRpi {
        non_rpi_quantity, ..
    } = &mut zero.observation.payload
    {
        *non_rpi_quantity = Some(0.0);
    }
    assert_eq!(r.apply(&zero), Some(RpiReducerOutcome::Applied));
    let c = RpiShellCapture::try_from((&r, &s, 100)).unwrap();
    assert_eq!(
        c.cursor
            .as_ref()
            .unwrap()
            .read(0)
            .unwrap()
            .total_quantity
            .to_bits(),
        (-0.0f64).to_bits()
    );
    let mut b = restore(&r, &s, 100);
    exact(&r, &b, &s, 100);
    let next = item(&s, u64::MAX, u64::MAX, 4.0);
    assert_eq!(r.apply(&next), b.apply(&next));
    exact(&r, &b, &s, u64::MAX);
    b = restore(&r, &s, u64::MAX);
    assert_eq!(r.apply(&next), b.apply(&next));
    exact(&r, &b, &s, u64::MAX);
}

#[test]
fn fixed_shell_capture_is_small_and_idle_cut_does_not_refresh_staleness() {
    println!(
        "RPI_SCHEMA2_CAPTURE=state_bytes={};capture_bytes={}",
        std::mem::size_of::<RpiShellState>(),
        std::mem::size_of::<RpiShellCapture>()
    );
    assert!(std::mem::size_of::<RpiShellState>() < 1024);
    assert!(std::mem::size_of::<RpiShellCapture>() < 2048);
    let s = settings();
    let r = populated(&s);
    let cut = u64::MAX;
    let restored = restore(&r, &s, cut);
    exact(&r, &restored, &s, cut);
    assert_eq!(
        restored.metrics()[0].availability,
        ObservationAvailability::Authoritative
    );
    let c = RpiShellCapture::try_from((&r, &s, cut)).unwrap();
    assert!(std::sync::Arc::ptr_eq(&c.state.settings, &s));
    assert!(std::sync::Arc::ptr_eq(
        c.cursor.as_ref().unwrap().settings(),
        &s
    ));
}
