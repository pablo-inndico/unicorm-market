#![cfg(test)]
//! Maximum-state FUNCTIONAL proof on the real pipeline/child, not a benchmark.
use super::{fixtures::Fixture, native_support, *};
use crate::observation_pipeline::ingress::IngressOutcome;
use std::time::Duration;
use v2_market_dataset::continuation::CandidateScope;
use v2_market_observation::*;

const ROWS: u64 = 262_144;
pub(super) fn input(fixture: &Fixture, sequence: u64, time_base_us: u64) -> TypedObservation {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::FuturesPublicTrade,
        IdentityProvenance::PayloadVerified,
        1,
        fixture.settings.revision(),
        fixture.settings.fingerprint(),
    );
    let received = time_base_us.checked_add(sequence).unwrap();
    let quantity = native_support::quantity(sequence);
    let missing = sequence % 7 == 0;
    Observation::new(
        ObservationHeader::new(
            DataClass::DirectMarketEvent,
            ObservationFamily::ExecutedTrade,
            ProviderSampleIdentity::new(source, sequence, received - 1, received).unwrap(),
            [
                Some(LimitationCode::ProviderAggregatedExecution),
                missing.then_some(LimitationCode::MissingNonRpiQuantity),
            ]
            .into_iter()
            .flatten(),
        ),
        ObservationPayload::ExecutedTradeRpi {
            side: TradeSide::Buy,
            buyer_is_maker: false,
            price: 100.0,
            total_quantity: quantity,
            non_rpi_quantity: (!missing).then_some(quantity * 0.75),
        },
    )
}
pub(super) fn send(
    fixture: &Fixture,
    range: std::ops::RangeInclusive<u64>,
    time_base_us: u64,
) -> Result<(), String> {
    for sequence in range {
        let outcome = fixture
            .pipeline
            .try_publish_direct(input(fixture, sequence, time_base_us), &fixture.settings);
        if outcome != IngressOutcome::Accepted {
            return Err(format!(
                "native input {sequence} failed without retry: {outcome:?}"
            ));
        }
    }
    Ok(())
}
pub(super) fn observed(fixture: &Fixture, expected: u64, deadline: Instant) -> Result<(), String> {
    loop {
        if let Some(snapshot) = fixture.pipeline.cache.try_snapshot() {
            if snapshot.settings_revision != fixture.settings.revision()
                || snapshot.settings_fingerprint != fixture.settings.fingerprint()
            {
                return Err("native published snapshot has wrong Settings".into());
            }
            if let Some(family) = snapshot
                .families
                .iter()
                .find(|f| f.family == ObservationFamily::ExecutedTrade)
            {
                if family.lost != 0 || family.telemetry.lineage_overflow != 0 {
                    return Err("native input loss is visible".into());
                }
                if family.observed > expected {
                    return Err("native input duplicated or unexpected producer".into());
                }
                if family.observed == expected && family.last_sequence == expected {
                    if family
                        .coverage
                        .is_none_or(|c| c.retained_samples != expected.min(ROWS) as usize)
                    {
                        return Err(
                            "native retained coverage differs from actual input count".into()
                        );
                    }
                    return Ok(());
                }
            }
        }
        if Instant::now() >= deadline {
            return Err("native parent did not finish the bounded admitted batch".into());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn status(fixture: &Fixture) -> Option<Status> {
    fixture
        .pipeline
        .cache
        .probe_for_test()?
        .export_route_for_test()?
        .status()
}
struct Evidence {
    completed: Status,
    header: Box<crate::observation_pipeline::owner::continuation::ParentCaptureHeader>,
    scope: CandidateScope,
    time_base_us: u64,
}
fn collect(fixture: &Fixture) -> Result<Evidence, String> {
    let time_base_us = crate::now_us()
        .checked_sub(1_000_000)
        .ok_or("invalid Unix origin")?;
    let seed_deadline = Instant::now() + Duration::from_secs(5);
    let mut accepted = 0;
    while accepted < ROWS {
        let end = accepted
            .checked_add(4096)
            .ok_or("seed counter overflow")?
            .min(ROWS);
        send(fixture, accepted + 1..=end, time_base_us)?;
        observed(fixture, end, seed_deadline)?;
        accepted = end;
    }
    fixture.activate_base();
    let start_deadline = Instant::now() + Duration::from_secs(2);
    let streaming = loop {
        if let Some(state) = status(fixture) {
            match state.phase {
                Phase::Streaming => break state,
                Phase::Failed | Phase::Quarantined => {
                    return Err(format!("maximum native export failed: {:?}", state.failure));
                }
                Phase::Complete => {
                    return Err("missed parent/export overlap window; no retry permitted".into());
                }
                _ => {}
            }
        }
        if Instant::now() >= start_deadline {
            return Err("actual maximum child never streamed".into());
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    let header = fixture
        .pipeline
        .cache
        .probe_for_test()
        .ok_or("missing native probe")?
        .take_parent_header()?
        .ok_or("missing actual parent descriptor")?;
    if header
        .rpi
        .domain
        .is_none_or(|d| d.retained_samples != ROWS as usize || d.last_sequence != Some(ROWS))
    {
        return Err("actual parent did not capture the full original maximum range".into());
    }
    if streaming.capture.as_deref() != Some(&fixture.capture)
        || streaming.fence != Some(header.fence)
        || !Arc::ptr_eq(&streaming.settings, &fixture.settings)
        || !Arc::ptr_eq(&header.settings, &fixture.settings)
    {
        return Err("maximum native stream is not bound to actual capture/Settings/fence".into());
    }
    send(fixture, ROWS + 1..=ROWS + 128, time_base_us)?;
    observed(fixture, ROWS + 128, Instant::now() + Duration::from_secs(2))?;
    let overlap = status(fixture).ok_or("native overlap status unavailable")?;
    if overlap.phase != Phase::Streaming
        || overlap.serial != streaming.serial
        || overlap.capture != streaming.capture
        || overlap.fence != streaming.fence
    {
        return Err(
            "parent did not progress while the SAME actual export remained nonterminal".into(),
        );
    }
    let completed = fixture.wait_complete_status()?;
    if completed.serial != streaming.serial
        || completed.capture.as_deref() != Some(&fixture.capture)
        || completed.fence != Some(header.fence)
        || completed.rows_written != ROWS as u32
        || completed.frames_completed != 519
    {
        return Err("actual maximum completion omitted/relabelled state or rows".into());
    }
    let scope = CandidateScope {
        capture: fixture.capture.clone(),
        fence: header.fence,
        admitted_at_us: header.admitted_at_us,
        expected_rpi_rows: ROWS as u32,
    };
    Ok(Evidence {
        completed,
        header,
        scope,
        time_base_us,
    })
}
/// Cold TEST setup; the reader is the existing try-only diagnostic route lookup.
pub(super) fn await_live_route(
    settings: &SharedSettingsSnapshot,
    deadline: Instant,
    mut read: impl FnMut() -> Option<Arc<Control>>,
) -> Result<Arc<Control>, String> {
    let mut retained = None;
    loop {
        if Instant::now() >= deadline {
            return Err("actual route setup deadline expired".into());
        }
        if retained.is_none() {
            retained = read();
        }
        if let Some(route) = retained.as_ref() {
            if !Arc::ptr_eq(&route.settings, settings) {
                return Err("actual route Settings mismatch".into());
            }
            if route.terminal_for_test() {
                return Err("actual route is terminal".into());
            }
            if route.is_live() {
                if Instant::now() >= deadline {
                    return Err("actual route setup deadline expired".into());
                }
                if !route.rejection.enable() {
                    return Err("actual diagnostic route was already armed".into());
                }
                if Instant::now() >= deadline {
                    return Err("actual route setup deadline expired".into());
                }
                return Ok(retained.take().expect("retained actual route"));
            }
        }
        // No metadata/base/probe guard crosses this cold fixture wait.
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn cold_route_setup_waits_for_actual_probe_attachment_and_arms_same_instance() {
    let settings = v2_runtime_core::SettingsPort::new()
        .apply(v2_runtime_core::SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let (control, _, _) = super::spec::component_control(
        settings.clone(),
        &BaseCaptureRunId::new("setup-a").unwrap(),
        Arc::new(AtomicBool::new(true)),
    );
    let probe =
        crate::observation_pipeline::publication_probe::PublicationProbe::new(settings.clone());
    let mut reads = 0;
    let result = await_live_route(&settings, Instant::now() + Duration::from_secs(2), || {
        reads += 1;
        if reads == 2 {
            probe.attach_export_route(&control);
        }
        probe.export_route_for_test()
    });
    let actual = result.expect("one-shot absence consumed setup before route attachment");
    assert!(Arc::ptr_eq(&actual, &control));
    assert_eq!(reads, 2);
    assert_eq!(actual.rejection.snapshot(), Ok(None));
    assert!(
        !actual.rejection.enable(),
        "same route was not armed exactly once"
    );
}

#[test]
fn cold_route_setup_expiry_precedes_acceptance_even_with_a_live_route() {
    let settings = v2_runtime_core::SettingsPort::new()
        .apply(v2_runtime_core::SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let (control, _, _) = super::spec::component_control(
        settings.clone(),
        &BaseCaptureRunId::new("setup-a").unwrap(),
        Arc::new(AtomicBool::new(true)),
    );
    let result = await_live_route(&settings, Instant::now() - Duration::from_secs(1), || {
        Some(control.clone())
    });
    assert!(
        result.err().is_some_and(|e| e.contains("deadline")),
        "expired setup accepted a route"
    );
    assert!(
        control.rejection.snapshot().is_err(),
        "expired setup armed the route"
    );
}

#[test]
fn cold_route_setup_absence_or_refusal_ends_at_original_deadline() {
    let settings = v2_runtime_core::SettingsPort::new()
        .apply(v2_runtime_core::SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let deadline = Instant::now() + Duration::from_millis(2);
    let result = await_live_route(&settings, deadline, || None);
    assert!(
        result.err().is_some_and(|e| e.contains("deadline")),
        "refusal bypassed bounded setup"
    );
}

#[test]
fn cold_route_setup_retains_pending_instance_instead_of_selecting_a_replacement() {
    let settings = v2_runtime_core::SettingsPort::new()
        .apply(v2_runtime_core::SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let (receipt, _publisher) = JoinReceipt::pair();
    let pending = Control::new(settings.clone(), None, receipt, 128);
    assert!(
        !pending.terminal_for_test(),
        "unbound child was called terminal"
    );
    let mut reads = 0;
    let result = await_live_route(&settings, Instant::now() + Duration::from_secs(2), || {
        reads += 1;
        Some(pending.clone())
    });
    assert!(
        result.err().is_some_and(|e| e.contains("deadline")),
        "pending initialization was called failed"
    );
    assert_eq!(
        reads, 1,
        "pending instance was absent or replaced by a new lookup"
    );
}

#[test]
fn cold_route_setup_rejects_mismatch_and_known_terminal_without_arming() {
    for mismatch in [false, true] {
        let settings = v2_runtime_core::SettingsPort::new()
            .apply(v2_runtime_core::SettingsCandidate::minimal("BTCUSDT"))
            .unwrap();
        let (control, _, _) = super::spec::component_control(
            settings.clone(),
            &BaseCaptureRunId::new("setup-a").unwrap(),
            Arc::new(AtomicBool::new(true)),
        );
        let expected = if mismatch {
            Arc::new((*settings).clone())
        } else {
            settings
        };
        if !mismatch {
            control.stop();
        }
        let mut reads = 0;
        let result = await_live_route(&expected, Instant::now() + Duration::from_secs(2), || {
            reads += 1;
            Some(control.clone())
        });
        let error = result.err().expect("invalid route was accepted");
        assert!(error.contains(if mismatch { "mismatch" } else { "terminal" }));
        assert_eq!(reads, 1);
        assert!(control.rejection.snapshot().is_err());
    }
}

pub(super) fn run_maximum() {
    let mut fixture = Fixture::start_deferred("actual-maximum");
    let mut diagnostic_route = None;
    let proof = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let route = await_live_route(
            &fixture.settings,
            Instant::now() + Duration::from_secs(2),
            || {
                fixture
                    .pipeline
                    .cache
                    .probe_for_test()
                    .and_then(|p| p.export_route_for_test())
            },
        )?;
        diagnostic_route = Some(route);
        collect(&fixture)
    }));
    let rejection = diagnostic_route
        .as_ref()
        .ok_or("actual diagnostic route missing")
        .and_then(|route| route.rejection.snapshot());
    drop(diagnostic_route); // No diagnostic route handle crosses actual cleanup.
    let joined_and_released = fixture.finish();
    assert!(
        joined_and_released,
        "actual maximum owner/child/payload cleanup unconfirmed; artifacts={}",
        fixture.root.display()
    );
    eprintln!(
        "MAX_NATIVE_CONTEXT_DIAGNOSTIC {:?}",
        rejection.map(|record| record.map(|r| (
            r.guard,
            r.serial,
            r.cancellation,
            r.checked_at >= r.deadline,
            r.deadline
                .saturating_duration_since(r.checked_at)
                .as_micros(),
            r.checked_at
                .saturating_duration_since(r.deadline)
                .as_micros()
        )))
    );
    let evidence = proof
        .unwrap()
        .expect("actual maximum production path did not satisfy its functional contract");
    assert_eq!(
        rejection,
        Ok(None),
        "successful maximum had unarmed, faulty or rejected context evidence"
    );
    let path = evidence
        .completed
        .path
        .as_ref()
        .expect("actual maximum completed path");
    native_support::verify_file(
        path,
        &evidence.scope,
        &evidence.header,
        evidence.time_base_us,
    )
    .expect("actual maximum File differs from parent/full-row oracle");
    eprintln!(
        "MAX_NATIVE_FUNCTIONAL rows=262144 state_frames=4 row_frames=515 parent_progress=128 joined=true artifacts={}",
        fixture.root.display()
    );
}
