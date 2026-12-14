use super::super::continuation::{ParentCapture, ParentCaptureError};
use super::super::shutdown_spec::{fixture, publish_trade, shutdown};
use super::*;
use std::panic::{AssertUnwindSafe, catch_unwind};
use v2_market_observation::continuation::{ContinuationError, ProcessingClock, ProcessingFence};

fn fence(state: &OwnerState) -> ProcessingFence {
    state.processing.as_ref().unwrap().current_fence().unwrap()
}
fn trade(state: &mut OwnerState, sequence: u64) {
    publish_trade(state, sequence);
    state.current = state.receiver.try_next();
    assert!(state.current.is_some());
    assert!(state.process_current_unit(&mut |_| {}) == ProcessingDisposition::Continue);
}
fn finish(mut state: OwnerState, root: std::path::PathBuf) {
    shutdown(&mut state);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn actual_ordinary_attempt_advances_common_fence() {
    let (mut state, _audit, root) = fixture("parent-ordinary-fence", false);
    state.publish();
    let before = state.processing.as_ref().unwrap().current_fence().unwrap();
    publish_trade(&state, 1);
    state.current = state.receiver.try_next();
    assert!(state.current.is_some());
    assert!(state.process_current_unit(&mut |_| {}) == ProcessingDisposition::Continue);
    let after = state.processing.as_ref().unwrap().current_fence().unwrap();
    shutdown(&mut state);
    std::fs::remove_dir_all(root).unwrap();
    assert_eq!(after.instance(), before.instance());
    assert_eq!(
        after.ordinal(),
        before.ordinal() + 1,
        "the real ordinary unit must finish a new common fence"
    );
}

#[test]
fn actual_parent_capture_keeps_full_settings_one_fence_and_original_fixed_states() {
    use crate::observation_pipeline::{
        family_state::continuation::FamilyContinuationState,
        open_interest_owner::continuation::OpenInterestShellState,
        reference_owner::continuation::ReferenceShellState,
        rpi_trade::continuation::RpiShellCapture,
    };
    let (mut state, _audit, root) = fixture("parent-composite", false);
    state.publish();
    trade(&mut state, 1);
    let before = fence(&state);
    let mut capture = ParentCapture::try_from(&state).unwrap();
    let h = capture.as_ref();
    assert_eq!(h.fence, before);
    let settings = &state.settings;
    for shared in [
        &h.settings,
        &h.reference.settings,
        &h.open_interest.settings,
        &h.open_interest.history_ledger.settings,
        &h.families.settings,
        &h.rpi.settings,
    ] {
        assert!(Arc::ptr_eq(shared, settings));
    }
    let cut = h.admitted_at_us;
    assert_eq!(
        h.reference,
        ReferenceShellState::try_from((&state.reference, settings, cut)).unwrap()
    );
    assert_eq!(
        h.open_interest,
        OpenInterestShellState::try_from((&state.open_interest, settings, cut)).unwrap()
    );
    assert_eq!(
        h.families,
        FamilyContinuationState::try_from((state.families.as_slice(), settings, cut)).unwrap()
    );
    assert_eq!(
        h.rpi,
        RpiShellCapture::try_from((&state.rpi_trade, settings, cut))
            .unwrap()
            .state
    );
    assert_eq!(capture.next(), None);
    assert_eq!(
        fence(&state),
        before,
        "cold capture must not advance or refresh live state"
    );
    trade(&mut state, 2);
    assert_eq!(fence(&state).ordinal(), before.ordinal() + 1);
    assert_eq!(state.families[0].observed, 2);
    finish(state, root);
}

#[test]
fn failed_publication_still_finishes_quality_mutation_and_advances_fence() {
    let (mut state, _audit, root) = fixture("parent-publication", false);
    let before = ParentCapture::try_from(&state).unwrap();
    assert_eq!(
        before.as_ref().fence.ordinal(),
        0,
        "F0 precedes first publication"
    );
    let cache = state.cache.clone();
    cache.with_write_lock(|| state.publish());
    assert!(state.dirty && state.cache.try_snapshot().is_none());
    let after = ParentCapture::try_from(&state).unwrap();
    assert_eq!(after.as_ref().fence.ordinal(), 1);
    assert_ne!(
        before.as_ref().open_interest.history.recorder_state,
        after.as_ref().open_interest.history.recorder_state,
        "the existing OI quality projection must run even when publication fails"
    );
    state.publish();
    assert!(!state.dirty);
    assert_eq!(fence(&state).ordinal(), 2);
    finish(state, root);
}

#[test]
fn ordinary_and_timer_interruption_leave_pending_then_recovery_invalidates() {
    for point in [
        OwnerPoint::BeforeOrdinary,
        OwnerPoint::AfterOrdinary,
        OwnerPoint::BeforeTimer,
        OwnerPoint::AfterTimer,
    ] {
        let (mut state, _audit, root) = fixture("parent-interrupted-unit", false);
        let timer = matches!(point, OwnerPoint::BeforeTimer | OwnerPoint::AfterTimer);
        if !timer {
            publish_trade(&state, 1);
            state.current = state.receiver.try_next();
        }
        let interrupted = catch_unwind(AssertUnwindSafe(|| {
            let mut hook = |p| {
                if p == point {
                    panic!("controlled parent unit interruption");
                }
            };
            if timer {
                state.refresh_unit(123, &mut hook);
            } else {
                state.process_current_unit(&mut hook);
            }
        }));
        assert!(interrupted.is_err());
        assert_eq!(
            state.processing.as_ref().unwrap().current_fence(),
            Err(ContinuationError::TransitionInFlight)
        );
        assert!(ParentCapture::try_from(&state).is_err());
        if timer {
            let frame = crate::observation_pipeline::open_interest_owner::continuation::OpenInterestShellState::try_from(
                (&state.open_interest, &state.settings, u64::MAX)).unwrap();
            assert_eq!(
                frame.assessed_at_us, 123,
                "clock must begin before pre-hook timer mutations"
            );
        }
        state.recover_panic(
            interrupted.unwrap_err(),
            "controlled parent unit interruption",
        );
        assert_eq!(
            state.processing.as_ref().unwrap().current_fence(),
            Err(ContinuationError::ClockInvalidated)
        );
        assert!(ParentCapture::try_from(&state).is_err());
        finish(state, root);
    }
}

#[test]
fn audit_totals_and_no_checkpoint_timer_are_real_completed_units() {
    let (mut state, _audit, root) = fixture("parent-control-units", false);
    state.sync_audit_totals_unit();
    assert_eq!(fence(&state).ordinal(), 1);
    state.refresh_unit(123, &mut |_| {});
    assert_eq!(fence(&state).ordinal(), 2);
    assert!(!state.timer_active && state.timer_recorder.is_none());
    assert!(ParentCapture::try_from(&state).is_ok());
    finish(state, root);
}

#[test]
fn exhausted_or_missing_clock_does_not_suppress_existing_trade_processing() {
    for absent in [false, true] {
        let (mut state, _audit, root) = fixture("parent-clock-exhaustion", false);
        let instance = fence(&state).instance();
        state.processing = (!absent)
            .then(|| ProcessingClock::from_fence(ProcessingFence::new(instance, u64::MAX)));
        trade(&mut state, 1);
        assert_eq!(state.families[0].observed, 1);
        assert!(!state.failed && !state.ingress.is_closed());
        assert!(ParentCapture::try_from(&state).is_err());
        if !absent {
            assert_eq!(
                state.processing.as_ref().unwrap().current_fence(),
                Err(ContinuationError::ClockInvalidated)
            );
        }
        finish(state, root);
    }
}

#[test]
fn retained_failure_closing_markers_and_capture_error_never_change_live_clock() {
    let (mut state, _audit, root) = fixture("parent-capture-gates", false);
    let original = fence(&state);
    for marker in 0..7 {
        match marker {
            0 => state.failed = true,
            1 => state.disposal_failed = true,
            2 => state.timer_active = true,
            3 => state.loss_in_flight = true,
            4 => state.loss_cursor = 1,
            5 => state.running.store(false, Ordering::Release),
            _ => state.shutdown_started = Some(Instant::now()),
        }
        assert!(ParentCapture::try_from(&state).is_err());
        assert_eq!(fence(&state), original);
        state.failed = false;
        state.disposal_failed = false;
        state.timer_active = false;
        state.loss_in_flight = false;
        state.loss_cursor = 0;
        state.running.store(true, Ordering::Release);
        state.shutdown_started = None;
    }
    state.families[0].last_receive_time_us = u64::MAX;
    assert!(matches!(
        ParentCapture::try_from(&state),
        Err(ParentCaptureError::Shell(_))
    ));
    assert_eq!(fence(&state), original);
    state.families[0].last_receive_time_us = 0;
    trade(&mut state, 1);
    assert_eq!(state.families[0].observed, 1);
    shutdown(&mut state);
    assert!(ParentCapture::try_from(&state).is_err());
    assert_eq!(
        state.processing.as_ref().unwrap().current_fence(),
        Err(ContinuationError::ClockInvalidated)
    );
    std::fs::remove_dir_all(root).unwrap();
}

fn unrecorded_owner(capacity: usize) -> OwnerState {
    use crate::observation_pipeline::{
        ingress::ObservationIngress,
        open_interest_audit::{CaptureBindingAuthority, OpenInterestAuditIngress},
        open_interest_source::supervisor::OpenInterestHistorySupervisor,
        owner_context::ObservationOwnerContext,
        status::ObservationCache,
    };
    use std::sync::{RwLock, atomic::AtomicBool};
    use v2_runtime_core::{SettingsCandidate, SettingsPort};
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.executed_trade_bridge = true;
    c.observation_policy.high_rate_queue_capacity = capacity;
    let settings = SettingsPort::new().apply(c).unwrap();
    let authority = CaptureBindingAuthority::default();
    let (ingress, receiver) =
        ObservationIngress::bounded_linked(settings.clone(), None, authority.clone());
    let (audit, audit_receiver) = OpenInterestAuditIngress::bounded_with_gate(
        4,
        authority.clone(),
        ingress.publication_gate(),
    );
    let context = ObservationOwnerContext {
        recording_root: None,
        base_recorder_status: None,
        current_open_interest_status: Arc::new(RwLock::new(None)),
        history_supervisor: Arc::new(OpenInterestHistorySupervisor::start().unwrap()),
        audit_ingress: audit,
        audit_receiver,
        capture_authority: authority,
    };
    OwnerState::new(
        receiver,
        ingress,
        settings,
        ObservationCache::new(),
        Arc::new(AtomicBool::new(true)),
        context,
    )
}

fn rpi(state: &mut OwnerState, generation: u64, seq: u64, valid: bool) -> ProcessingDisposition {
    use crate::observation_pipeline::{
        ingress::IngressOutcome, mapper::ObservationWorkItem, open_interest_audit::CaptureBinding,
    };
    use v2_market_observation::*;
    let s = &state.settings;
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
    let observation = Observation::new(
        ObservationHeader::new(
            DataClass::DirectMarketEvent,
            ObservationFamily::ExecutedTrade,
            ProviderSampleIdentity::new(source, seq, seq, seq).unwrap(),
            [],
        ),
        ObservationPayload::ExecutedTradeRpi {
            side: TradeSide::Buy,
            buyer_is_maker: false,
            price: 100.0,
            total_quantity: if valid { 1.0 } else { -1.0 },
            non_rpi_quantity: Some(0.5),
        },
    );
    assert_eq!(
        state.ingress.try_publish(ObservationWorkItem {
            point: Default::default(),
            observation,
            settings: s.clone(),
            admitted_at_us: 0,
            capture_binding: CaptureBinding::unbound()
        }),
        IngressOutcome::Accepted
    );
    state.current = state.receiver.try_next();
    state.process_current_unit(&mut |_| {})
}

#[test]
fn actual_rpi_reset_rejection_finishes_unit_without_erasing_older_cache() {
    let mut state = unrecorded_owner(64);
    assert!(rpi(&mut state, 1, 1, true) == ProcessingDisposition::Continue);
    let before = ParentCapture::try_from(&state).unwrap();
    assert!(rpi(&mut state, 2, 2, false) == ProcessingDisposition::SkipPublication);
    let after = ParentCapture::try_from(&state).unwrap();
    assert_eq!(
        after.as_ref().fence.ordinal(),
        before.as_ref().fence.ordinal() + 1
    );
    // Keep this historical selector while pinning the accepted retirement contract.
    assert!(before.as_ref().rpi.latest.is_some());
    assert_eq!(after.as_ref().rpi.latest, None);
    assert_eq!(after.as_ref().rpi.coverage, None);
    assert_eq!(state.rpi_trade.latest_fact(), None);
    assert_eq!(after.as_ref().rpi.domain.unwrap().retained_samples, 0);
    assert!(state.current.is_none());
    shutdown(&mut state);
}

#[test]
fn compact_prefix_then_original_suffix_yields_every_actual_row_once() {
    let mut state = unrecorded_owner(128);
    for seq in 1..=3000 {
        assert!(rpi(&mut state, 1, seq, true) == ProcessingDisposition::Continue);
    }
    let before = fence(&state);
    let capture = ParentCapture::try_from(&state).unwrap();
    assert_eq!(capture.as_ref().rpi.domain.unwrap().retained_samples, 3000);
    let rows = capture.collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(rows.len(), 3000);
    for (i, row) in rows.iter().enumerate() {
        assert_eq!(row.receive_time_us, i as u64 + 1);
        assert_eq!(row.total_quantity.to_bits(), 1.0f64.to_bits());
        assert_eq!(row.rpi_quantity.map(f64::to_bits), Some(0.5f64.to_bits()));
        assert!(!row.missing_provider_quantity);
    }
    assert_eq!(fence(&state), before);
    shutdown(&mut state);
}

#[test]
fn empty_short_and_exact_prefix_preserve_deferred_reset_and_owner_loss_checks() {
    use v2_market_observation::RpiContinuationError;
    for count in [0, 1, 2048] {
        let mut state = unrecorded_owner(64);
        for seq in 1..=count {
            rpi(&mut state, 1, seq, true);
        }
        let mut capture = ParentCapture::try_from(&state).unwrap();
        rpi(&mut state, 2, count + 1, false);
        for _ in 0..count {
            assert!(capture.next().unwrap().is_ok());
        }
        assert_eq!(
            capture.next(),
            Some(Err(RpiContinuationError::Reset)),
            "count={count}"
        );
        assert_eq!(capture.next(), None);
        shutdown(&mut state);

        let mut state = unrecorded_owner(64);
        for seq in 1..=count {
            rpi(&mut state, 1, seq, true);
        }
        let mut capture = ParentCapture::try_from(&state).unwrap();
        shutdown(&mut state);
        drop(state);
        for _ in 0..count {
            assert!(capture.next().unwrap().is_ok());
        }
        assert_eq!(
            capture.next(),
            Some(Err(RpiContinuationError::OwnerGone)),
            "count={count}"
        );
        assert_eq!(capture.next(), None);
    }
}

#[test]
fn copied_prefix_overwrite_is_legal_but_unread_suffix_overwrite_fails() {
    use v2_market_observation::RpiContinuationError;
    let mut state = unrecorded_owner(64);
    for seq in 1..=2048 {
        rpi(&mut state, 1, seq, true);
    }
    let capture = ParentCapture::try_from(&state).unwrap();
    for seq in 2049..=4096 {
        rpi(&mut state, 1, seq, true);
    }
    let original = capture.collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(original.len(), 2048);
    assert_eq!(original[0].receive_time_us, 1);
    shutdown(&mut state);

    let mut state = unrecorded_owner(128);
    for seq in 1..=3000 {
        rpi(&mut state, 1, seq, true);
    }
    let mut capture = ParentCapture::try_from(&state).unwrap();
    for seq in 3001..=6145 {
        rpi(&mut state, 1, seq, true);
    }
    for _ in 0..2048 {
        assert!(capture.next().unwrap().is_ok());
    }
    assert_eq!(capture.next(), Some(Err(RpiContinuationError::Overwritten)));
    assert_eq!(capture.next(), None);
    assert!(!state.failed);
    assert_eq!(state.families[0].observed, 6145);
    shutdown(&mut state);
}

fn audit_row() -> v2_market_data_binance::HistoricalOpenInterestRow {
    v2_market_data_binance::HistoricalOpenInterestRow {
        symbol: "BTCUSDT".to_owned(),
        period: "5m".to_owned(),
        open_interest_compatibility_base: 2.5,
        provider_reported_value: 100.0,
        period_end_us: 1001,
        request_started_us: 1100,
        received_at_us: 1201,
        source_revision: 7,
        source_fingerprint: 99,
        sampler_generation: 3,
        request_sequence: 1,
    }
}

#[test]
fn audit_and_loss_units_finish_once_or_stay_pending_through_actual_interruption() {
    for (loss, point) in [
        (false, None),
        (true, None),
        (false, Some(OwnerPoint::BeforeAudit)),
        (false, Some(OwnerPoint::AfterAudit)),
        (true, Some(OwnerPoint::BeforeLoss)),
        (true, Some(OwnerPoint::AfterLoss)),
    ] {
        let (mut state, audit, root) = fixture("parent-audit-loss", false);
        if loss {
            state.ingress.record_loss(
                crate::observation_pipeline::ingress::ObservationIngressLoss {
                    family: v2_market_observation::ObservationFamily::ExecutedTrade,
                    source_generation: 1,
                    provider_sequence: 11,
                    event_time_us: 12,
                    receive_time_us: 13,
                },
            );
        } else {
            let (d, l) =
                crate::observation_pipeline::open_interest_audit::settings_mismatch_from_row(
                    &audit_row(),
                )
                .unwrap();
            audit.try_publish_settings_mismatch(d, l);
            state.sync_audit_totals_unit();
        }
        let before = fence(&state);
        let mut hook_hits = 0;
        let result = catch_unwind(AssertUnwindSafe(|| {
            let mut hook = |p| {
                if Some(p) == point {
                    hook_hits += 1;
                    panic!("controlled parent audit/loss interruption");
                }
            };
            if loss {
                state.drain_losses(&mut hook);
            } else {
                state.apply_audit(&mut hook);
            }
        }));
        let panicked = result.is_err();
        let phase_after_unit = state.processing.as_ref().unwrap().current_fence();
        let capture_ok = ParentCapture::try_from(&state).is_ok();
        let retained_clear = state.current_audit.is_none() && state.losses.is_none();
        if let Err(payload) = result {
            state.recover_panic(payload, "controlled parent audit/loss interruption");
        }
        let phase_after_recovery = state.processing.as_ref().unwrap().current_fence();
        // Always perform actual cleanup/join before semantic assertions, even
        // if a missing hook unexpectedly lets the attempted unit return.
        finish(state, root);
        if point.is_some() {
            assert_eq!(
                hook_hits, 1,
                "the intended audit/loss hook must run exactly once"
            );
            assert!(
                panicked,
                "requested interruption must not pass via normal completion"
            );
            assert_eq!(phase_after_unit, Err(ContinuationError::TransitionInFlight));
            assert!(!capture_ok);
            assert_eq!(
                phase_after_recovery,
                Err(ContinuationError::ClockInvalidated)
            );
        } else {
            assert_eq!(hook_hits, 0);
            assert!(
                !panicked,
                "normal audit and loss controls must return successfully"
            );
            assert_eq!(phase_after_unit.unwrap().ordinal(), before.ordinal() + 1);
            assert!(retained_clear && capture_ok);
        }
    }
}

#[test]
fn historical_and_family_rejection_early_returns_finish_the_original_unit() {
    use crate::observation_pipeline::{
        ingress::IngressOutcome, mapper::ObservationWorkItem, open_interest_audit::CaptureBinding,
    };
    use v2_market_observation::{
        DataClass, ObservationFamily, ObservationPayload, SourceRoute, TradeSide,
    };
    for history in [false, true] {
        let (mut state, _audit, root) = fixture("parent-early-return", false);
        let mut row = audit_row();
        row.source_revision = state.settings.revision();
        row.source_fingerprint = state.settings.fingerprint();
        let mut observation =
            crate::observation_pipeline::open_interest_source::map_historical_open_interest(
                &row,
                &state.settings,
            )
            .unwrap();
        if !history {
            observation.header.family = ObservationFamily::ExecutedTrade;
            observation.header.data_class = DataClass::DirectMarketEvent;
            observation.header.sample.source.route = SourceRoute::FuturesPublicTrade;
            observation.payload = ObservationPayload::ExecutedTrade {
                side: TradeSide::Buy,
                price: 100.0,
                total_quantity: 1.0,
            };
            let mut newer = observation;
            newer.header.sample.source.source_generation = 4;
            let newer = ObservationWorkItem {
                point: Default::default(),
                observation: newer,
                settings: state.settings.clone(),
                admitted_at_us: 0,
                capture_binding: CaptureBinding::unbound(),
            };
            assert!(
                state
                    .receiver
                    .apply_family_state(&mut state.families, &newer, &state.settings)
                    .is_some()
            );
        }
        assert_eq!(
            state.ingress.try_publish(ObservationWorkItem {
                point: Default::default(),
                observation,
                settings: state.settings.clone(),
                admitted_at_us: 0,
                capture_binding: CaptureBinding::unbound()
            }),
            IngressOutcome::Accepted
        );
        state.current = state.receiver.try_next();
        let before = fence(&state);
        assert!(state.process_current_unit(&mut |_| {}) == ProcessingDisposition::SkipPublication);
        assert_eq!(fence(&state).ordinal(), before.ordinal() + 1);
        assert!(state.current.is_none());
        finish(state, root);
    }
}

#[test]
fn short_prefix_still_observes_real_deadline_without_new_market_input() {
    use v2_market_observation::RpiContinuationError;
    let mut state = unrecorded_owner(64);
    rpi(&mut state, 1, 1, true);
    let mut capture = ParentCapture::try_from(&state).unwrap();
    let before = fence(&state);
    std::thread::sleep(Duration::from_millis(2050));
    assert!(capture.next().unwrap().is_ok());
    assert_eq!(capture.next(), Some(Err(RpiContinuationError::Expired)));
    assert_eq!(capture.next(), None);
    assert_eq!(fence(&state), before);
    assert!(!state.failed);
    shutdown(&mut state);
}

#[test]
fn pending_clock_and_all_other_retained_handles_refuse_capture() {
    let (mut state, audit, root) = fixture("parent-retained-handles", false);
    state.timer_recorder = state.recorder.recorder.clone();
    assert!(ParentCapture::try_from(&state).is_err());
    state.timer_recorder = None;
    state.losses = Some(state.ingress.take_bound_losses());
    assert!(ParentCapture::try_from(&state).is_err());
    state.losses = None;
    publish_trade(&state, 1);
    state.current = state.receiver.try_next();
    assert!(ParentCapture::try_from(&state).is_err());
    state.process_current_unit(&mut |_| {});
    let (d, l) =
        crate::observation_pipeline::open_interest_audit::settings_mismatch_from_row(&audit_row())
            .unwrap();
    audit.try_publish_settings_mismatch(d, l);
    state.current_audit = state.audit.try_next();
    assert!(ParentCapture::try_from(&state).is_err());
    state.apply_audit(&mut |_| {});
    let ticket = state.processing.as_mut().unwrap().begin().unwrap();
    assert!(matches!(
        ParentCapture::try_from(&state),
        Err(ParentCaptureError::Clock(
            ContinuationError::TransitionInFlight
        ))
    ));
    drop(ticket);
    assert!(ParentCapture::try_from(&state).is_err());
    finish(state, root);
}

#[test]
fn composite_rejects_equal_but_different_parent_settings_allocation() {
    let mut state = unrecorded_owner(64);
    let original = state.settings.clone();
    let before = fence(&state);
    // Controlled invalid parent construction: the actual OI owner retains A,
    // while RPI/Reference would receive equal-but-distinct parent allocation B.
    state.settings = Arc::new((*original).clone());
    let rejected = ParentCapture::try_from(&state).is_err();
    state.settings = original;
    assert_eq!(fence(&state), before);
    shutdown(&mut state);
    assert!(
        rejected,
        "one composite must preserve actual shared allocation, not only equal contents"
    );
}

#[test]
#[ignore = "explicit actual-parent maximum profile; run alone in release"]
fn actual_parent_maximum_profile_captures_bounded_prefix_and_complete_original_stream() {
    assert!(
        !cfg!(debug_assertions),
        "run this diagnostic in the release profile"
    );
    let mut state = unrecorded_owner(8192);
    let started = Instant::now();
    for seq in 1..=262_144 {
        assert!(rpi(&mut state, 1, seq, true) == ProcessingDisposition::Continue);
    }
    let population_us = started.elapsed().as_micros();
    let before = fence(&state);
    assert_eq!(before.ordinal(), 262_144);
    let started = Instant::now();
    let capture = ParentCapture::try_from(&state).unwrap();
    let capture_us = started.elapsed().as_micros();
    assert_eq!(capture.as_ref().rpi.domain.unwrap().capacity, 262_144);
    let mut count = 0u64;
    let mut checksum = 0u64;
    for row in capture {
        let row = row.unwrap();
        count += 1;
        assert_eq!(row.receive_time_us, count);
        checksum += row.receive_time_us;
    }
    let export_us = started.elapsed().as_micros();
    assert_eq!(count, 262_144);
    assert_eq!(checksum, 34_359_869_440);
    assert_eq!(fence(&state), before);
    println!(
        "ACTUAL_PARENT_CAPTURE=rows={count};checksum={checksum};population_us={population_us};capture_us={capture_us};export_us={export_us};prefix_max_bytes=65536;fixed_capture_bytes={};actual_child=false;allocator_rss_fairness=false",
        std::mem::size_of::<ParentCapture>()
    );
    shutdown(&mut state);
}

#[cfg(unix)]
#[test]
#[ignore = "isolated actual-owner diagnostic TDD; explicit exact child"]
fn actual_owner_diagnostic_covers_real_unit() {
    use crate::observation_pipeline_spec::{
        diagnostic_unit_child, processing_timing_spec::actual_owner as diag,
    };
    diagnostic_unit_child(
        "observation_pipeline::owner::run::continuation_spec::actual_owner_diagnostic_covers_real_unit",
        || {
            let mut state = unrecorded_owner(64);
            let settings = state.settings.clone();
            assert!(diag::configure(settings.clone(), true));
            assert!(rpi(&mut state, 1, 1, true) == ProcessingDisposition::Continue);
            let actual_fence = fence(&state);
            let observed = state.families[0].observed;
            let same_settings = Arc::ptr_eq(&state.settings, &settings);
            let summary = diag::snapshot().unwrap();
            shutdown(&mut state);
            assert_eq!(observed, 1);
            assert!(same_settings);
            assert_eq!(actual_fence.ordinal(), 1);
            let record = summary.summary.unwrap();
            assert_eq!(
                record.completed[diag::Unit::Ordinary as usize],
                1,
                "the actual real ordinary unit must emit whole-unit diagnostic evidence"
            );
            assert_eq!(
                record.last.unwrap().completed_ordinal,
                Some(actual_fence.ordinal())
            );
            assert_eq!(record.instance, Some(actual_fence.instance()));
        },
    );
}

#[cfg(unix)]
#[test]
#[ignore = "isolated actual-owner diagnostic TDD; explicit exact child"]
fn disabled_owner_diagnostic_records_nothing_and_keeps_real_fence() {
    use crate::observation_pipeline_spec::{
        diagnostic_unit_child, processing_timing_spec::actual_owner as diag,
    };
    diagnostic_unit_child(
        "observation_pipeline::owner::run::continuation_spec::disabled_owner_diagnostic_records_nothing_and_keeps_real_fence",
        || {
            let mut state = unrecorded_owner(64);
            assert!(diag::configure(state.settings.clone(), false));
            rpi(&mut state, 1, 1, true);
            let actual_fence = fence(&state);
            let no_record = diag::snapshot().unwrap().summary.is_none();
            let observed = state.families[0].observed;
            shutdown(&mut state);
            assert!(no_record);
            assert_eq!(observed, 1);
            assert_eq!(actual_fence.ordinal(), 1);
        },
    );
}

#[cfg(unix)]
#[test]
#[ignore = "isolated actual-owner diagnostic TDD; explicit exact child"]
fn actual_owner_diagnostic_covers_control_units_and_interruption_without_completing_clock() {
    use crate::observation_pipeline_spec::{
        diagnostic_unit_child, processing_timing_spec::actual_owner as diag,
    };
    diagnostic_unit_child(
        "observation_pipeline::owner::run::continuation_spec::actual_owner_diagnostic_covers_control_units_and_interruption_without_completing_clock",
        || {
            let (mut state, audit, root) = fixture("diagnostic-control-units", false);
            assert!(diag::configure(state.settings.clone(), true));
            state.publish();
            let (d, l) =
                crate::observation_pipeline::open_interest_audit::settings_mismatch_from_row(
                    &audit_row(),
                )
                .unwrap();
            audit.try_publish_settings_mismatch(d, l);
            state.sync_audit_totals_unit();
            state.apply_audit(&mut |_| {});
            state.ingress.record_loss(
                crate::observation_pipeline::ingress::ObservationIngressLoss {
                    family: v2_market_observation::ObservationFamily::ExecutedTrade,
                    source_generation: 1,
                    provider_sequence: 9,
                    event_time_us: 9,
                    receive_time_us: 9,
                },
            );
            state.drain_losses(&mut |_| {});
            state.refresh_unit(123, &mut |point| {
                if point == OwnerPoint::BeforeTimer {
                    let p = diag::probe();
                    assert!(p.available);
                    assert!(matches!(p.current.unwrap().unit, diag::Unit::Timer));
                    std::thread::sleep(Duration::from_millis(12));
                }
            });
            let complete = diag::snapshot().unwrap().summary.unwrap();
            let completed_fence = fence(&state);
            publish_trade(&state, 1);
            state.current = state.receiver.try_next();
            let interrupted = catch_unwind(AssertUnwindSafe(|| {
                state.process_current_unit(&mut |p| {
                    if p == OwnerPoint::AfterOrdinary {
                        panic!("controlled diagnostic whole-unit interruption");
                    }
                });
            }));
            let pending = state.processing.as_ref().unwrap().current_fence();
            let sample = diag::snapshot().unwrap().summary.unwrap();
            let observed = state.families[0].observed;
            state.recover_panic(
                interrupted.unwrap_err(),
                "controlled diagnostic whole-unit interruption",
            );
            finish(state, root);
            for kind in [
                diag::Unit::Totals,
                diag::Unit::Audit,
                diag::Unit::Timer,
                diag::Unit::Publication,
                diag::Unit::Loss,
            ] {
                assert_eq!(
                    complete.completed[kind as usize], 1,
                    "missing whole control unit {kind:?}"
                );
            }
            assert_eq!(completed_fence.ordinal(), 5);
            assert!(
                complete.worst_wall[diag::Unit::Timer as usize]
                    .unwrap()
                    .wall_us
                    >= 12000
            );
            assert_eq!(pending, Err(ContinuationError::TransitionInFlight));
            assert_eq!(sample.interrupted, 1);
            assert_eq!(sample.completed[diag::Unit::Ordinary as usize], 0);
            assert_eq!(observed, 1);
        },
    );
}
