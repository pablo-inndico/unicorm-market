use super::super::retirement::{RetirementLedger, TerminalPublication};
use super::*;
use crate::observation_pipeline::ingress::{
    IngressOutcome, ObservationIngress, ObservationReceiver,
};
use std::sync::{Arc, RwLock};
use v2_market_data_binance::HistoricalOpenInterestSampler;
use v2_runtime_core::{SettingsCandidate, SettingsPort, SharedSettingsSnapshot};
mod server;

fn settings(pair: &str, enabled: bool) -> SharedSettingsSnapshot {
    let mut candidate = SettingsCandidate::minimal(pair);
    candidate
        .observation_policy
        .historical_open_interest_sampler = enabled;
    SettingsPort::new().apply(candidate).unwrap()
}
struct Case {
    active: Option<HistoricalOpenInterestSampler>,
    plan: OpenInterestHistoryPlan,
    receiver: Option<ObservationReceiver>,
    status: Arc<RwLock<HistorySupervisorStatus>>,
    totals: HistoricalSourceTotals,
    sequence: u64,
}
fn with_source(ingress: bool, check: impl FnOnce(&mut Case)) {
    let settings = settings("BTCUSDT", true);
    let (server, source) = server::Server::source(&settings, 7);
    let (destination, receiver) = if ingress {
        let (sender, receiver) = ObservationIngress::bounded(settings.clone());
        (Some(sender), Some(receiver))
    } else {
        (None, None)
    };
    let mut case = Case {
        active: Some(source),
        plan: OpenInterestHistoryPlan::new(settings, destination),
        receiver,
        status: Arc::new(RwLock::new(HistorySupervisorStatus::default())),
        totals: HistoricalSourceTotals::default(),
        sequence: 0,
    };
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(&mut case)));
    retire_active(
        &mut case.active,
        Some(&case.plan),
        case.totals,
        &case.status,
        &mut case.sequence,
        RetirementReason::SupervisorStop,
    );
    drop(case);
    drop(server);
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }
}

#[test]
fn pending_destination_keeps_the_batch_armed_in_the_bounded_queue() {
    with_source(false, |case| {
        let mut restart = None;
        assert!(
            poll_active(
                &mut case.active,
                Some(&case.plan),
                &mut restart,
                Some(&case.plan.key()),
                &mut case.totals,
                &case.status,
                &mut case.sequence
            )
            .is_none()
        );
        assert_eq!(
            case.active.as_ref().unwrap().status().worker.queue_depth,
            1,
            "no destination must not consume/disarm the only batch"
        );
        let terminal = retire_active(
            &mut case.active,
            Some(&case.plan),
            case.totals,
            &case.status,
            &mut case.sequence,
            RetirementReason::SupervisorStop,
        )
        .unwrap();
        assert_eq!(terminal.dropped_rows, 7);
    });
}

fn replace(case: &mut Case, next: OpenInterestHistoryPlan) {
    let mut key = Some(case.plan.key());
    let mut target = Some(case.plan.clone());
    let mut generation = 9;
    let mut restart = None;
    let mut started = true;
    let mut failure = None;
    let mut pending = false;
    apply_plan(
        next.clone(),
        &mut case.active,
        &mut key,
        &mut target,
        &mut generation,
        &mut restart,
        &mut started,
        &mut failure,
        &case.status,
        &mut case.sequence,
        &mut pending,
        &mut case.totals,
        |_, _| Err("fixture new-source start refused without external network".into()),
    );
    assert!(Arc::ptr_eq(&target.unwrap().settings, &next.settings));
}

#[test]
fn disablement_and_transport_replacement_keep_old_source_loss_separate() {
    for next in [settings("BTCUSDT", false), settings("ETHUSDT", true)] {
        with_source(true, |case| {
            let old = case.plan.settings.clone();
            replace(case, OpenInterestHistoryPlan::new(next.clone(), None));
            let status = case.status.read().unwrap();
            let ledger = &status.retirement;
            let receipt = ledger.latest.as_ref().expect("terminal receipt");
            assert!(Arc::ptr_eq(&receipt.settings, &old));
            assert_eq!(receipt.transport.pair, "BTCUSDT");
            assert_eq!(receipt.worker.worker.sampler_generation, 9);
            assert_eq!(receipt.worker.worker.source_revision, old.revision());
            assert_eq!(receipt.worker.worker.source_fingerprint, old.fingerprint());
            assert_eq!(receipt.worker.dropped_rows, 7, "retired queue rows");
            assert_eq!(receipt.cumulative.2, 7);
            assert!(receipt.shutdown.is_ok());
            assert!(receipt.terminal_at_us > 0);
            assert_eq!(
                receipt.publication,
                TerminalPublication::Ingress(IngressOutcome::Accepted)
            );
            assert_eq!(ledger.unscoped_dropped_rows, 7);
            assert_eq!(
                status.dropped_rows, 0,
                "new source must not inherit old loss"
            );
            assert!(Arc::ptr_eq(status.settings.as_ref().unwrap(), &next));
            drop(status);
            assert!(
                case.receiver.as_mut().unwrap().try_next().is_some(),
                "old-plan quality admitted"
            );
        });
    }
}

#[test]
fn terminal_receipt_survives_poison_and_remains_readable_after_stop() {
    with_source(false, |case| {
        let poison = case.status.clone();
        assert!(
            std::thread::spawn(move || {
                let _held = poison.write().unwrap();
                panic!("controlled metadata poison");
            })
            .join()
            .is_err()
        );
        retire_active(
            &mut case.active,
            Some(&case.plan),
            case.totals,
            &case.status,
            &mut case.sequence,
            RetirementReason::SupervisorStop,
        );
        let mut supervisor = super::super::OpenInterestHistorySupervisor::start().unwrap();
        supervisor.status = case.status.clone();
        let status = supervisor
            .status()
            .expect("poisoned receipt remains readable");
        assert_eq!(status.retirement.unscoped_dropped_rows, 7);
        assert_eq!(
            status.retirement.latest.unwrap().publication,
            TerminalPublication::NoIngress
        );
        let held = case.status.write().unwrap_err().into_inner();
        assert!(
            supervisor.status().is_none(),
            "contention remains nonblocking"
        );
        drop(held);
    });
}

#[test]
fn replacing_receipts_keeps_unscoped_totals_without_readding_cumulative_counts() {
    with_source(false, |case| {
        let first = retire_active(
            &mut case.active,
            Some(&case.plan),
            case.totals,
            &case.status,
            &mut case.sequence,
            RetirementReason::Disconnected,
        )
        .unwrap();
        let first_receipt = case
            .status
            .read()
            .unwrap()
            .retirement
            .latest
            .as_ref()
            .unwrap()
            .as_ref()
            .clone();
        let mut ledger = RetirementLedger::default();
        ledger.record(first_receipt.clone());
        let mut second = first_receipt;
        second.cumulative = (1_000, 500, 700);
        ledger.record(second);
        assert_eq!(ledger.retired_generations, 2);
        assert_eq!(ledger.overwritten_receipts, 1);
        assert_eq!(ledger.unscoped_requests, first.worker.requests * 2);
        assert_eq!(ledger.unscoped_dropped_rows, 14);
        ledger.unscoped_dropped_rows = u64::MAX;
        ledger.record(ledger.latest.as_ref().unwrap().as_ref().clone());
        assert_eq!(ledger.unscoped_dropped_rows, u64::MAX);
    });
}
