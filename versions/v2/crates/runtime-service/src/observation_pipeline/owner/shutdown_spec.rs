use super::state::{OwnerPoint, OwnerState};
use crate::evidence_pipeline_worker::capture_fixture::CaptureFixture;
use crate::observation_pipeline::{
    ingress::{IngressOutcome, ObservationIngress},
    open_interest_audit::{CaptureBindingAuthority, OpenInterestAuditIngress},
    open_interest_source::supervisor::OpenInterestHistorySupervisor,
    owner_context::ObservationOwnerContext,
    status::ObservationCache,
};
use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc, RwLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use v2_market_dataset::{BaseCaptureRunId, ObservationRecorderSet};
use v2_market_observation::ObservationFamily;
use v2_runtime_core::{SettingsCandidate, SettingsPort};
static NEXT_ROOT: AtomicU64 = AtomicU64::new(1);

#[path = "blocked_fixture_spec.rs"]
mod blocked_fixture_spec;
#[path = "wait_diagnostic_spec.rs"]
mod diagnostic;
pub(super) use diagnostic::{Gate as WaitGate, begin_step as begin_wait_step, note_gate};
use diagnostic::{Phase as WaitPhase, Scope as WaitScope};

pub(super) fn fixture(
    label: &str,
    blocked_trade: bool,
) -> (OwnerState, OpenInterestAuditIngress, PathBuf) {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.companion_recording_enabled = true;
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.reference_price_bridge = true;
    candidate
        .observation_policy
        .historical_open_interest_sampler = true;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    let root = std::env::temp_dir().join(format!(
        "v2-owner-finalization-{}-{}",
        std::process::id(),
        NEXT_ROOT.fetch_add(1, Ordering::Relaxed),
    ));
    if blocked_trade {
        let family_root = ObservationRecorderSet::family_root(
            &root,
            settings.revision(),
            settings.fingerprint(),
            &BaseCaptureRunId::new(label).unwrap(),
            ObservationFamily::ExecutedTrade,
        );
        fs::create_dir_all(&family_root).unwrap();
        fs::write(
            family_root.join(".writer.lock"),
            std::process::id().to_string(),
        )
        .unwrap();
    }
    let mut base = crate::evidence_recorder::empty_recorder_status();
    base.source_revision = settings.revision();
    base.source_fingerprint = settings.fingerprint();
    base.capture_run_id = label.to_owned();
    let capture = CaptureFixture::new(&settings, Arc::new(RwLock::new(base.clone())));
    let authority = CaptureBindingAuthority::default();
    let (ingress, receiver) = ObservationIngress::bounded_linked(
        settings.clone(),
        Some(capture.link()),
        authority.clone(),
    );
    let (audit, audit_receiver) = OpenInterestAuditIngress::bounded_with_gate(
        4,
        authority.clone(),
        ingress.publication_gate(),
    );
    let context = ObservationOwnerContext {
        recording_root: Some(root.clone()),
        base_recorder_status: Some(Arc::new(RwLock::new(base))),
        current_open_interest_status: Arc::new(RwLock::new(None)),
        history_supervisor: Arc::new(OpenInterestHistorySupervisor::start().unwrap()),
        audit_ingress: audit.clone(),
        audit_receiver,
        capture_authority: authority,
    };
    let mut state = OwnerState::new(
        receiver,
        ingress,
        settings,
        ObservationCache::new(),
        Arc::new(AtomicBool::new(true)),
        context,
    );
    let wait = WaitScope::begin(WaitPhase::Startup);
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let refreshed = state.supervisor.refresh_snapshot(&mut state.recorder);
        let ready = state.recorder.recorder.is_some();
        diagnostic::startup(refreshed, ready);
        if ready {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "real linked recorder did not start; thread={:?}; root={}; trace={:?}; child={:?}",
            std::thread::current().name(),
            root.display(),
            wait.snapshot(),
            state.supervisor.fixture_diagnostic()
        );
        std::thread::sleep(Duration::from_micros(1_000));
    }
    (state, audit, root)
}

pub(super) fn shutdown(state: &mut OwnerState) {
    let wait = WaitScope::begin(WaitPhase::Shutdown);
    let deadline = Instant::now() + Duration::from_secs(2);
    while !state.shutdown_step(&mut |_| {}) {
        assert!(
            Instant::now() < deadline,
            "retained owner cleanup did not complete; thread={:?}; root=UNAVAILABLE_ON_OWNER_STATE; trace={:?}; child={:?}",
            std::thread::current().name(),
            wait.snapshot(),
            state.supervisor.fixture_diagnostic()
        );
        std::thread::sleep(Duration::from_micros(1_000));
    }
    assert!(
        state.supervisor.is_finished(),
        "actual native child join is required"
    );
}

pub(super) fn publish_trade(state: &OwnerState, sequence: u64) {
    use v2_runtime_core::{
        AggressorSide, AggressorTradeEvent, MarketEvent, SourceIdentity, SourceVenue,
    };
    let event = MarketEvent::AggressorTrade(AggressorTradeEvent {
        source: SourceIdentity {
            venue: SourceVenue::FuturesPerpetual,
            instrument: "BTCUSDT".to_owned(),
            sequence,
            event_time_us: sequence,
            receive_time_us: sequence + 1,
            source_revision: state.settings.revision(),
            source_fingerprint: state.settings.fingerprint(),
        },
        side: AggressorSide::Buy,
        price: 100.0,
        quantity: 1.0,
    });
    let item =
        crate::observation_pipeline::mapper::map_accepted_event(&event, &state.settings).unwrap();
    assert_eq!(state.ingress.try_publish(item), IngressOutcome::Accepted);
}

#[test]
fn owner_shutdown_returns_the_actual_failed_child_result_instead_of_discarding_it() {
    let (mut state, _audit, root) = fixture("failed-child-result", true);
    shutdown(&mut state);
    assert!(
        state.child_result.as_ref().unwrap().is_err(),
        "fixture did not produce a real writer failure"
    );
    let actual = state.supervisor.stop_and_join(Duration::ZERO);
    let reason = state.failures.finish().unwrap_err();
    assert!(actual.is_err());
    assert!(
        reason.contains("failed-child-result"),
        "owner erased the child's actual failure: {reason}"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn normal_retained_owner_keeps_existing_trade_processing_and_same_full_settings() {
    let (mut state, _audit, root) = fixture("normal-retained", false);
    let settings = state.settings.clone();
    publish_trade(&state, 1);
    state.running.store(false, Ordering::Release);
    state.drive(&mut |_| {});
    assert!(Arc::ptr_eq(&settings, &state.settings));
    assert_eq!(state.families[0].observed, 1);
    assert!(state.supervisor.is_finished());
    assert!(state.child_result.as_ref().unwrap().is_ok());
    state.failures.finish().unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn loop_then_cleanup_unwind_never_reexecutes_the_failed_transition_or_erases_child_result() {
    for loop_point in [
        OwnerPoint::OrdinaryPopped,
        OwnerPoint::BeforeOrdinary,
        OwnerPoint::AfterOrdinary,
    ] {
        for cleanup_point in [OwnerPoint::BeforeChildJoin, OwnerPoint::AfterChildJoin] {
            let (mut state, _audit, root) = fixture("owner-double-unwind", false);
            let settings = state.settings.clone();
            for sequence in 1..=3 {
                publish_trade(&state, sequence);
            }
            let mut loop_panics = 0;
            let mut cleanup_panics = 0;
            state.drive(&mut |point| {
                if point == loop_point && loop_panics == 0 {
                    loop_panics += 1;
                    panic!("controlled owner loop unwind");
                }
                if point == cleanup_point && cleanup_panics == 0 {
                    cleanup_panics += 1;
                    panic!("controlled owner cleanup unwind");
                }
            });
            assert_eq!((loop_panics, cleanup_panics), (1, 1));
            assert!(Arc::ptr_eq(&settings, &state.settings));
            assert_eq!(
                state.families[0].observed,
                u64::from(loop_point == OwnerPoint::AfterOrdinary)
            );
            assert!(
                state.current.is_none() && state.current_audit.is_none() && state.losses.is_none()
            );
            assert!(state.authority.is_quiescent() && state.supervisor.is_finished());
            assert!(state.child_result.as_ref().unwrap().is_err());
            let reason = state.failures.finish().unwrap_err();
            assert!(reason.contains("owner loop panicked"));
            assert!(
                reason.contains("failure_events=3;"),
                "diagnostic erased or duplicated: {reason}"
            );
            fs::remove_dir_all(root).unwrap();
        }
    }
}

#[path = "recovery_spec.rs"]
mod recovery_spec;
