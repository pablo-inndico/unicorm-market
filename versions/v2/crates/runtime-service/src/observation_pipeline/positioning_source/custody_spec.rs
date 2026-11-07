use super::fixture::*;
use super::*;

#[test]
fn old_response_transfers_original_full_arc_after_identity_only_apply() {
    let (port, old) = settings();
    let custody = PositioningCustody::new(old.clone(), 3).unwrap();
    let first = bound(&custody, 1);
    let mut c = old.candidate().clone();
    c.leverage = 3.0;
    c.observation_policy.global_account_ratio_stale_after_us += 1;
    let new = port.apply(c).unwrap();
    custody.replace(new.clone()).unwrap();
    let second = bound(&custody, 2);
    assert_eq!(first.source_revision, old.revision());
    assert_eq!(second.source_revision, new.revision());
    let a = custody.take_response(&response(first)).unwrap();
    let b = custody.take_response(&response(second)).unwrap();
    assert!(Arc::ptr_eq(&a, &old));
    assert!(Arc::ptr_eq(&b, &new));
    assert_eq!((a.candidate().leverage, b.candidate().leverage), (1.0, 3.0));
    assert_eq!(custody.health().unwrap().bindings, 0);
}

#[test]
fn forged_delivery_never_consumes_the_real_binding() {
    let (_, settings) = settings();
    let custody = PositioningCustody::new(settings.clone(), 3).unwrap();
    let real = bound(&custody, 1);
    for case in 0..6 {
        let mut fake = real;
        match case {
            0 => fake.source_revision += 1,
            1 => fake.source_fingerprint ^= 1,
            2 => fake.sampler_generation += 1,
            3 => fake.request_sequence += 1,
            4 => fake.symbol = AdapterPairIdentity::new("ETHUSDT").unwrap(),
            _ => fake.period_us += 1,
        }
        assert!(custody.take_response(&response(fake)).is_err());
    }
    assert!(Arc::ptr_eq(
        &custody.take_response(&response(real)).unwrap(),
        &settings
    ));
}

#[test]
fn refusal_and_transport_notices_preserve_identity_arc_and_only_real_clocks() {
    let (_, settings) = settings();
    let custody = PositioningCustody::new(settings.clone(), 3).unwrap();
    let first = bound(&custody, 1);
    let second = bound(&custody, 2);
    custody.output_refused(response(first), GlobalAccountOutputRefusal::Full);
    custody.request_failed(second, GlobalAccountRequestFailure::RateLimited);
    let a = custody.take_notice().unwrap().unwrap();
    let b = custody.take_notice().unwrap().unwrap();
    assert_eq!(a.request, first);
    assert_eq!(
        a.outcome,
        CustodyOutcome::Refused(response(first), GlobalAccountOutputRefusal::Full)
    );
    assert_eq!(b.request, second);
    assert_eq!(
        b.outcome,
        CustodyOutcome::Failed(second, GlobalAccountRequestFailure::RateLimited)
    );
    assert!(Arc::ptr_eq(&a.settings, &settings) && Arc::ptr_eq(&b.settings, &settings));
    assert!(custody.take_notice().unwrap().is_none());
    assert!(!custody.health().unwrap().fail_closed);
}

#[test]
fn fixed_quota_and_distinct_allocation_budget_do_not_grow_with_polling() {
    let (_, settings) = settings();
    let custody = PositioningCustody::new(settings.clone(), 3).unwrap();
    let initial = custody.health().unwrap().requested_bytes;
    for seq in 1..=98 {
        bound(&custody, seq);
    }
    assert_eq!(custody.bind(request(99)), Err(Error::Capacity));
    assert_eq!(custody.health().unwrap().requested_bytes, initial);
    assert!(initial < SETTINGS_BYTES);
    for seq in 1..=98 {
        let mut r = request(seq);
        r.source_revision = settings.revision();
        r.source_fingerprint = settings.fingerprint();
        custody.take_response(&response(r)).unwrap();
    }
    assert_eq!(bound(&custody, 99).request_sequence, 99);
    println!("CUSTODY quota=98 requested_bytes={initial} maximum_bytes={SETTINGS_BYTES}");
}

#[test]
fn incompatible_replacement_and_unsupported_policy_preserve_existing_authority() {
    let (port, settings) = settings();
    let custody = PositioningCustody::new(settings.clone(), 3).unwrap();
    for case in 0..5 {
        let mut c = settings.candidate().clone();
        match case {
            0 => c.set_pair("ETHUSDT").unwrap(),
            1 => c.observation_policy.global_account_ratio_poll_us += 1,
            2 => c.recovery_backoff_us += 1,
            3 => c.observation_policy.global_account_ratio_sampler = false,
            _ => c.observation_policy.loss_lineage_capacity = 32,
        }
        if case == 1 {
            c.observation_policy.global_account_ratio_stale_after_us += 1;
        }
        let changed = port.apply(c).unwrap();
        assert!(custody.replace(changed).is_err());
    }
    let real = bound(&custody, 1);
    assert_eq!(real.source_revision, settings.revision());
    assert!(Arc::ptr_eq(
        &custody.take_response(&response(real)).unwrap(),
        &settings
    ));
    assert!(PositioningCustody::new(settings, 0).is_err());
    let legacy = v2_runtime_core::SettingsPort::new()
        .apply(v2_runtime_core::SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    assert!(PositioningCustody::new(legacy, 3).is_err());
}

#[test]
fn invalid_generation_symbol_period_and_sequence_are_rejected_before_binding() {
    let (_, settings) = settings();
    let custody = PositioningCustody::new(settings, 3).unwrap();
    for case in 0..6 {
        let mut r = request(1);
        match case {
            0 => r.sampler_generation = 0,
            1 => r.sampler_generation = 4,
            2 => r.market_family = FuturesMarketFamily::CoinM,
            3 => r.symbol = AdapterPairIdentity::new("ETHUSDT").unwrap(),
            4 => r.period_us += 1,
            _ => r.request_sequence = 2,
        }
        assert!(custody.bind(r).is_err());
    }
    bound(&custody, 1);
    assert_eq!(custody.bind(request(1)), Err(Error::InvalidSequence));
}

#[test]
fn contended_callback_latches_unknown_lineage_without_waiting_or_substitution() {
    let (_, settings) = settings();
    let custody = PositioningCustody::new(settings.clone(), 3).unwrap();
    let real = bound(&custody, 1);
    let guard = custody.state.lock().unwrap();
    assert_eq!(custody.bind(request(2)), Err(Error::Unavailable));
    custody.request_failed(real, GlobalAccountRequestFailure::Cancelled);
    drop(guard);
    let h = custody.health().unwrap();
    assert!(h.fail_closed);
    assert_eq!(h.unknown_lineage_overflows, 1);
    assert_eq!(custody.bind(request(2)), Err(Error::Unavailable));
    assert!(Arc::ptr_eq(
        &custody.take_response(&response(real)).unwrap(),
        &settings
    ));
}

#[test]
fn retirement_is_terminal_idempotent_and_retained_notices_are_not_duplicate_loss() {
    let (_, settings) = settings();
    let custody = PositioningCustody::new(settings.clone(), 3).unwrap();
    let first = bound(&custody, 1);
    let second = bound(&custody, 2);
    custody.request_failed(first, GlobalAccountRequestFailure::Parse);
    custody.retire();
    custody.retire();
    let h = custody.health().unwrap();
    assert!(h.retired && h.fail_closed);
    assert_eq!(h.unknown_lineage_overflows, 1);
    assert_eq!(custody.bind(request(3)), Err(Error::Retired));
    assert_eq!(custody.replace(settings.clone()), Err(Error::Retired));
    let notice = custody.take_notice().unwrap().unwrap();
    assert!(Arc::ptr_eq(&notice.settings, &settings));
    assert!(Arc::ptr_eq(
        &custody.take_response(&response(second)).unwrap(),
        &settings
    ));
    let clean = PositioningCustody::new(settings, 4).unwrap();
    clean.retire();
    assert!(!clean.health().unwrap().fail_closed);
}

#[test]
fn oversized_metadata_and_replacement_are_refused_without_mutating_full_settings() {
    let (port, settings) = settings();
    let custody = PositioningCustody::new(settings.clone(), 3).unwrap();
    let mut c = settings.candidate().clone();
    c.leverage = 2.0;
    let huge = port
        .apply_with_metadata(c, "fixture", &"x".repeat(SETTINGS_BYTES))
        .unwrap();
    assert_eq!(custody.replace(huge.clone()), Err(Error::Budget));
    assert!(matches!(
        PositioningCustody::new(huge, 3),
        Err(Error::Budget)
    ));
    let real = bound(&custody, 1);
    assert!(Arc::ptr_eq(
        &custody.take_response(&response(real)).unwrap(),
        &settings
    ));
}

#[test]
fn exhausted_unknown_lineage_counter_is_sticky_and_never_wraps() {
    let (_, settings) = settings();
    let custody = PositioningCustody::new(settings, 3).unwrap();
    let real = bound(&custody, 1);
    custody.overflow.store(u64::MAX, Ordering::Release);
    let guard = custody.state.lock().unwrap();
    custody.request_failed(real, GlobalAccountRequestFailure::Cancelled);
    drop(guard);
    let h = custody.health().unwrap();
    assert!(h.fail_closed);
    assert_eq!(h.unknown_lineage_overflows, u64::MAX);
    assert_eq!(custody.bind(request(2)), Err(Error::Unavailable));
}
