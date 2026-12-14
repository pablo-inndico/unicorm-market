#![cfg(test)]
//! QA 7.28. Run the ignored `bounded_shadow` test twice with the same Settings,
//! first with default features, then with `direction-measure`. Build the staged
//! `v2-flow-report` binary under the test profile first. The enabled run uses
//! its sibling binary and the sqlite3 CLI on PATH. Each child owns a fresh run
//! folder and no adapter, socket or dataset recorder is started.
#[cfg(feature = "direction-measure")]
#[test]
fn startup_guards() {
    use crate::{
        direction_owner::{DirectionOwner, spec::operation},
        entry_flow_start::start_flow,
    };
    let off = operation("");
    assert!(DirectionOwner::start(off.clone()).is_none());
    assert!(start_flow(&off, None, 1).unwrap().is_none());
    for prefix in ["", "direction.mode = measure\n"] {
        let real = operation(&format!("{prefix}execution.mode = real"));
        assert_eq!(
            start_flow(&real, None, 1).err().unwrap().to_string(),
            "real execution disabled"
        );
    }
}

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use crate::{EvidencePipeline, OperatorProjection, RuntimeState};
use v2_runtime_core::{
    BookValidity, DepthDelta, DepthSnapshot, FileSettingsRepository, InstrumentGrid, LatencyWindow,
    MarketEvent, SessionRuntime, SettingsCandidate, SettingsPort, SettingsRepository, TradeEvent,
};

const EVENTS: usize = 1024;
const INTERVAL: Duration = Duration::from_millis(3);
const WALL_LIMIT: Duration = Duration::from_secs(30);
const MIB: u64 = 1024 * 1024;
const BASE: u64 = 1_735_689_600_000_000;
const SECOND: u64 = 1_000_000;
const FROZEN: std::ops::Range<usize> = 400..680;
const OPERATION: &str = "direction.mode = measure
execution.mode = shadow
direction.log_capacity = 16
intake.merge_max_hold_us = 5000
intake.book_stale_after_us = 500000
barriers.min_span_secs = 20
barriers.min_samples = 16
barriers.target_cost_multiple = 5
cadence.baseline_period_secs = 10
execution.status_period_us = 1000000
retention.report_rows = 32
retention.run_bytes = 67108864";

fn event(index: usize, received: u64) -> MarketEvent {
    let at = BASE + index as u64 * SECOND;
    let symbol = "BTCUSDT".to_owned();
    if FROZEN.contains(&index) {
        return MarketEvent::Trade(TradeEvent {
            symbol,
            trade_id: index as u64,
            price: 99.8,
            quantity: 0.01,
            exchange_time_us: at,
            received_time_us: received,
        });
    }
    let grid = InstrumentGrid::decimal_atoms();
    let level = |price| grid.parse_exact_level(price, "5000").unwrap();
    let (mut bids, mut asks) = if index < 8 {
        (vec![level("99.999")], vec![level("100.001")])
    } else {
        (vec![level("99.799")], vec![level("99.801")])
    };
    if index == 0 {
        return MarketEvent::DepthSnapshot(DepthSnapshot {
            symbol,
            last_update_id: 1,
            source_generation: 1,
            grid,
            bids,
            asks,
            exchange_time_us: at,
            received_time_us: received,
        });
    }
    if index == 8 {
        bids.push(grid.parse_exact_level("99.999", "0").unwrap());
        asks.push(grid.parse_exact_level("100.001", "0").unwrap());
    }
    let previous = if index >= FROZEN.end {
        index - FROZEN.len()
    } else {
        index
    } as u64;
    MarketEvent::Depth(DepthDelta {
        symbol,
        first_update_id: previous,
        final_update_id: previous + 1,
        previous_final_update_id: Some(previous),
        source_generation: 1,
        grid,
        bids,
        asks,
        exchange_time_us: at,
        received_time_us: received,
    })
}

fn state(root: &Path) -> RuntimeState {
    let settings = SettingsPort::new();
    let mut staged = SettingsCandidate::minimal("BTCUSDT");
    staged.dataset_policy.enabled = false;
    let applied = settings.apply(staged.clone()).unwrap();
    let repository = FileSettingsRepository::new(root.join("settings.snapshot"));
    repository.save(&applied).unwrap();
    RuntimeState {
        runtime: SessionRuntime::new(settings.clone(), EVENTS),
        settings,
        staged,
        repository,
        status: String::new(),
        market_status: None,
        futures_market_status: None,
        spot_status: None,
        open_interest_status: None,
        market_enabled: false,
    }
}

fn resident_peak_bytes() -> u64 {
    let mut usage = std::mem::MaybeUninit::uninit();
    // The OS initializes rusage on a successful RUSAGE_SELF call.
    assert_eq!(
        unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) },
        0
    );
    let peak = unsafe { usage.assume_init() }.ru_maxrss as u64;
    if cfg!(target_os = "macos") {
        peak
    } else {
        peak * 1024
    }
}

fn wait_until(mut condition: impl FnMut() -> bool, context: &str) {
    let end = Instant::now() + Duration::from_secs(5);
    while !condition() {
        assert!(Instant::now() < end, "{context}");
        thread::sleep(Duration::from_millis(1));
    }
}

// Measure queue residence, service time and their total with a monotonic clock.
// Exchange time advances one synthetic second per event. Local receive stamps are
// from the host so the production worker can also age a frozen book on idle wakes.
fn drive(runtime: &Arc<Mutex<RuntimeState>>, evidence: &EvidencePipeline, progress: &AtomicUsize) {
    let projection = OperatorProjection::start();
    #[cfg(feature = "roadmap-5e")]
    let observation = crate::observation_pipeline::ObservationPipeline::new();
    let (send, recv) = mpsc::sync_channel(64);
    let producer = thread::spawn(move || {
        let start = Instant::now();
        let mut dropped = 0;
        for index in 0..EVENTS {
            thread::sleep(
                (start + INTERVAL * index as u32).saturating_duration_since(Instant::now()),
            );
            let item = event(index, crate::now_us());
            if send.try_send((Instant::now(), item)).is_err() {
                dropped += 1;
            }
        }
        dropped
    });
    let mut native_canonical = LatencyWindow::new(EVENTS);
    let mut queue = LatencyWindow::new(EVENTS);
    let mut processing = LatencyWindow::new(EVENTS);
    let mut end_to_end = LatencyWindow::new(EVENTS);
    for (sent, event) in recv {
        let started = Instant::now();
        queue.observe(started.duration_since(sent).as_micros() as u64);
        let rejected = crate::workers_market::accept_polled_event(
            runtime,
            &projection,
            evidence,
            Some(event),
            #[cfg(feature = "roadmap-5e")]
            None,
            #[cfg(feature = "roadmap-5e")]
            &observation,
        );
        let finished = Instant::now();
        processing.observe(finished.duration_since(started).as_micros() as u64);
        end_to_end.observe(finished.duration_since(sent).as_micros() as u64);
        assert!(rejected.is_none(), "{rejected:?}");
        let sample = runtime
            .lock()
            .unwrap()
            .runtime
            .coordinator_snapshot()
            .canonical_processing_latency
            .current_us
            .unwrap();
        native_canonical.observe(sample);
        progress.fetch_add(1, Ordering::Release);
    }
    let dropped = producer.join().unwrap();
    let state = runtime.lock().unwrap();
    let accepted = state.runtime.supervision().market_events_accepted;
    let book = state.runtime.market_snapshot();
    assert_eq!(accepted, EVENTS as u64);
    assert_eq!(state.runtime.canonical_revision(), EVENTS as u64);
    assert_eq!(book.validity, BookValidity::Valid);
    assert_eq!(book.last_update_id, (EVENTS - FROZEN.len()) as u64);
    assert_eq!(book.bids[0].price, 99.799);
    assert_eq!(book.asks[0].price, 99.801);
    wait_until(
        || evidence.status().processing.count == EVENTS,
        "evidence did not drain",
    );
    let status = evidence.status();
    let queues = state.runtime.coordinator_snapshot();
    let (body, lag, total) = (processing.summary(), queue.summary(), end_to_end.summary());
    println!(
        "runtime_receive_to_canonical_us={:?}",
        native_canonical.summary()
    );
    println!(
        "accepted={accepted} settings={} canonical_and_handoff_us={body:?} ingress_queue_us={lag:?} ingress_to_return_us={total:?} evidence_handoff_to_done_us={:?}",
        state
            .runtime
            .applied_settings_snapshot()
            .unwrap()
            .fingerprint(),
        status.processing
    );
    println!(
        "drops ingress={dropped} evidence={} projection={} publication={} persistence={} diagnostics={} evidence_queue_high={}",
        status.queue.drops,
        projection.drops(),
        queues.publication_queue.drops,
        queues.persistence_queue.drops,
        queues.diagnostics_queue.drops,
        status.queue.high_water_mark
    );
    assert_eq!(
        (dropped, status.queue.drops, status.recorder.records),
        (0, 0, 0)
    );
    assert_eq!(
        (
            queues.publication_queue.drops,
            queues.persistence_queue.drops,
            queues.diagnostics_queue.drops
        ),
        (0, 0, 0)
    );
    assert!(body.p95_us < 2_000 && lag.p99_us < 50_000);
    assert!(total.p99_us < 250_000 && total.max_us < 1_000_000);
}

fn run(root: &Path) {
    fs::write(root.join("operation.settings"), OPERATION).unwrap();
    let runtime = state(root);
    let progress = Arc::new(AtomicUsize::new(0));
    #[cfg(feature = "direction-measure")]
    let (evidence, keep) = {
        shadow::seed(root, &runtime);
        crate::operation_binding::start_evidence(64).unwrap()
    };
    #[cfg(not(feature = "direction-measure"))]
    let evidence = EvidencePipeline::start(64);
    #[cfg(feature = "direction-measure")]
    let report = {
        let root = root.to_owned();
        let progress = progress.clone();
        let crate::direction_log::DirectionLog::Written { writer, owner } =
            keep.direction_log.as_ref().unwrap()
        else {
            panic!("direction writer required");
        };
        let owner = owner.clone();
        let writer = writer.counters();
        thread::spawn(move || shadow::stall_and_report(&root, &progress, &owner, &writer))
    };
    drive(&Arc::new(Mutex::new(runtime)), &evidence, &progress);
    drop(evidence);
    #[cfg(feature = "direction-measure")]
    {
        report.join().unwrap();
        let counts = keep.direction_log.unwrap().finish();
        let flow = keep.flow.unwrap();
        let written = flow.writer.join();
        let read = |a: &std::sync::atomic::AtomicU64| a.load(Ordering::Acquire);
        println!(
            "direction={counts:?} flow_published={} flow_dropped={} flow_written={} flow_failed={} flow_panics={}",
            read(&flow.host.published),
            read(&flow.host.dropped),
            read(&written.written),
            read(&written.failed),
            read(&flow.host.failures)
        );
        assert_eq!(counts.published + counts.dropped, EVENTS as u64);
        assert!(counts.dropped > 0);
        assert_eq!((counts.written, counts.failed), (counts.published, 0));
        assert_eq!((read(&written.failed), read(&flow.host.failures)), (0, 0));
        drop(keep.status);
    }
    #[cfg(not(feature = "direction-measure"))]
    for file in ["direction.sqlite", "entry-flow.sqlite", "status.json"] {
        assert!(!root.join(file).exists(), "{file}");
    }
    let rss = resident_peak_bytes();
    println!("peak_runtime_rss_bytes={rss}");
    assert!(rss > 0 && rss < 256 * MIB);
    #[cfg(feature = "direction-measure")]
    {
        shadow::verify(root);
        assert!(resident_peak_bytes() < 256 * MIB);
    }
}

struct RunDir(PathBuf);
impl Drop for RunDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
#[ignore = "bounded 7.28 comparison; build v2-flow-report with --profile test for the enabled run"]
fn bounded_shadow() {
    const CHILD: &str = "V2_QA_728_CHILD_DIR";
    if let Some(dir) = std::env::var_os(CHILD) {
        run(Path::new(&dir));
        fs::write(Path::new(&dir).join("completed"), b"7.28").unwrap();
        return;
    }
    let exe = std::env::current_exe().unwrap();
    let path = exe
        .parent()
        .unwrap()
        .join(format!("qa728-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let dir = RunDir(path);
    let mut child = Command::new(&exe)
        .args([
            "--exact",
            "direction_qa_load_spec::bounded_shadow",
            "--ignored",
            "--nocapture",
        ])
        .env(CHILD, &dir.0)
        .env(
            "V2_OPERATION_SETTINGS_PATH",
            dir.0.join("operation.settings"),
        )
        .env("V2_DIRECTION_LOG_PATH", dir.0.join("direction.sqlite"))
        .env("V2_ENTRY_FLOW_PATH", dir.0.join("entry-flow.sqlite"))
        .env("V2_FLOW_STATUS_PATH", dir.0.join("status.json"))
        .env("V2_DATASET_PATH", dir.0.join("disabled-dataset"))
        .spawn()
        .unwrap();
    let start = Instant::now();
    let mut disk_peak = 0;
    loop {
        let bytes: u64 = fs::read_dir(&dir.0)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                match entry.metadata() {
                    Ok(meta) => meta.len(),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0,
                    Err(e) => panic!("{e}"),
                }
            })
            .sum();
        disk_peak = disk_peak.max(bytes);
        if start.elapsed() >= WALL_LIMIT || bytes > 64 * MIB {
            let _ = child.kill();
            let _ = child.wait();
            panic!("7.28 bound exceeded: {:?}, {bytes} bytes", start.elapsed());
        }
        if let Some(exit) = child.try_wait().unwrap() {
            assert!(exit.success(), "worker exited {exit}");
            assert_eq!(fs::read(dir.0.join("completed")).unwrap(), b"7.28");
            assert!(!dir.0.join("disabled-dataset").exists());
            println!(
                "feature={} elapsed_ms={} sampled_peak_run_bytes={disk_peak}",
                cfg!(feature = "direction-measure"),
                start.elapsed().as_millis()
            );
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(feature = "direction-measure")]
mod shadow {
    use super::*;
    use crate::direction_owner::spec::operation;
    use std::io::Write;
    use std::process::Stdio;
    use v2_execution_store::{FlowSink, SqliteFlowLog};

    pub(super) fn seed(root: &Path, runtime: &RuntimeState) {
        let op = operation(OPERATION);
        let applied = runtime.runtime.applied_settings_snapshot().unwrap();
        let scope = v2_direction_host::measurement_scope(applied, &op);
        fs::write(
            root.join("run.json"),
            serde_json::json!({
                "operation_settings_fingerprint": op.fingerprint().to_string(),
                "general_settings_snapshot_fingerprint": applied.fingerprint().to_string()
            })
            .to_string(),
        )
        .unwrap();
        // The recovered slot represents a previously protected Shadow position.
        // This run exercises recovery and its real stop, never manufactures an entry vote.
        let mut log = SqliteFlowLog::open_bounded(&root.join("entry-flow.sqlite"), &op).unwrap();
        log.claim_scope(&scope).unwrap();
        log.position(Some(&crate::entry_flow_host::spec::kept(
            &op,
            BASE - SECOND,
        )))
        .unwrap();
    }

    pub(super) fn stall_and_report(
        root: &Path,
        progress: &AtomicUsize,
        owner: &crate::direction_owner::DirectionCounters,
        writer: &v2_direction_store::WriterCounters,
    ) {
        wait_until(
            || progress.load(Ordering::Acquire) >= 380,
            "canonical warmup",
        );
        let mut sqlite = Command::new("sqlite3")
            .args(["-batch", "-bail", "direction.sqlite"])
            .current_dir(root)
            .stdin(Stdio::piped())
            .spawn()
            .expect("sqlite3 on PATH");
        let mut input = sqlite.stdin.take().unwrap();
        writeln!(
            input,
            ".timeout 2000\nBEGIN IMMEDIATE;\n.once reserved\nSELECT 1;"
        )
        .unwrap();
        wait_until(
            || fs::read(root.join("reserved")).as_deref().ok() == Some(b"1\n"),
            "SQLite write reservation",
        );
        let acquired = Instant::now();
        let from = progress.load(Ordering::Acquire);
        let drops = owner.dropped.load(Ordering::Acquire);
        wait_until(
            || owner.dropped.load(Ordering::Acquire) > drops,
            "real writer did not back up its optional lane",
        );
        let written = writer.written.load(Ordering::Acquire);
        let cli = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("v2-flow-report");
        let report = Command::new(cli)
            .arg(root)
            .output()
            .expect("build the staged v2-flow-report with --profile test");
        let text = String::from_utf8(report.stdout).unwrap();
        assert!(report.status.success(), "{:?}", report.stderr);
        assert!(
            text.contains("== SCOREBOARD ==")
                && text.contains("== CHAIN ==")
                && !text.contains("statistics unavailable:"),
            "{text}"
        );
        let page_rows: Vec<usize> = text
            .lines()
            .filter_map(|line| line.strip_prefix("rows="))
            .map(|line| line.split_whitespace().next().unwrap().parse().unwrap())
            .collect();
        assert_eq!(page_rows.len(), 2, "verified report coverage: {text}");
        assert!(page_rows.iter().all(|n| (1..=32).contains(n)));
        thread::sleep(Duration::from_millis(250).saturating_sub(acquired.elapsed()));
        let during = progress.load(Ordering::Acquire) - from;
        assert_eq!(
            writer.written.load(Ordering::Acquire),
            written,
            "direction writer advanced inside SQLite reservation"
        );
        println!(
            "verified_report_page_rows={page_rows:?} direction_drops_during_lock={}",
            owner.dropped.load(Ordering::Acquire) - drops
        );
        writeln!(input, "ROLLBACK;").unwrap();
        drop(input);
        assert!(sqlite.wait().unwrap().success());
        assert!(
            during > 16,
            "only {during} canonical calls returned during the write stall"
        );
        println!(
            "report_bytes={} locked_us={} canonical_calls_during_lock={during}",
            text.len(),
            acquired.elapsed().as_micros()
        );
    }

    pub(super) fn verify(root: &Path) {
        let path = root.join("entry-flow.sqlite");
        let rows = SqliteFlowLog::read_rows(&path).unwrap();
        let count = |kind: &str, verdict: &str| {
            rows.iter()
                .filter(|r| r.kind == kind && r.verdict == verdict)
                .count()
        };
        assert_eq!(rows.iter().filter(|r| r.kind == "resumed").count(), 1);
        assert_eq!(
            count("trade", "VenueStop"),
            1,
            "trades: {:?}",
            rows.iter()
                .filter(|r| r.kind == "trade")
                .collect::<Vec<_>>()
        );
        assert_eq!(rows.iter().filter(|r| r.kind == "trade").count(), 1);
        assert!(count("resolved", "Censored") > 0);
        let times = |idx: usize| BASE + idx as u64 * SECOND;
        assert!(
            !rows
                .iter()
                .any(|r| r.kind == "candidate" && (times(610)..times(680)).contains(&r.at_us))
        );
        assert!(
            rows.iter()
                .any(|r| r.kind == "candidate" && r.at_us >= times(680))
        );
        let dir = v2_direction_store::SqliteDirectionLog::read_only(&root.join("direction.sqlite"))
            .unwrap();
        let records = dir.records().unwrap();
        let stale = records
            .iter()
            .filter(|r| (times(610)..times(680)).contains(&r.instant_us))
            .collect::<Vec<_>>();
        assert!(
            !stale.is_empty()
                && stale
                    .iter()
                    .all(|r| r.reason == "Book(Stale)" && r.side.is_none())
        );
        assert!(
            records
                .iter()
                .any(|r| r.instant_us >= times(680) && r.reference_price.is_some())
        );
        let log = SqliteFlowLog::open(&path, operation(OPERATION).fingerprint()).unwrap();
        assert!(log.open_position().unwrap().is_none());
        let v2_entry_flow::LedgerStart::Restored(closes) = log.ledger(times(EVENTS)).unwrap()
        else {
            panic!("untrusted ledger")
        };
        assert_eq!(closes.len(), 1);
        println!(
            "stale_measurements={} censored_paths={} ledger_closes={}",
            stale.len(),
            count("resolved", "Censored"),
            closes.len()
        );
    }

    #[test]
    fn risk_veto_survives_a_sided_candidate() {
        use v2_entry_flow::{Direction, FlowRecord, LedgerStart, Verdict};
        let op = operation(OPERATION);
        let (mut host, reader) =
            crate::entry_flow_host::FlowHost::start(op.clone(), BASE, None, &LedgerStart::fresh())
                .unwrap()
                .unwrap();
        let mut vetoes = 0;
        for second in 0..65 {
            let mut book = crate::direction_owner::spec::market(second * SECOND);
            book.bids = vec![v2_runtime_core::BookLevel {
                price: 99.999,
                quantity: 5000.,
            }]
            .into();
            book.asks = vec![v2_runtime_core::BookLevel {
                price: 100.001,
                quantity: 5000.,
            }]
            .into();
            host.observe(&book);
            host.decide(
                &v2_entry_flow::Instant {
                    at_us: book.last_exchange_time_us,
                    side: Some(Direction::Up),
                    ceiling_bps: None,
                    floor_bps: None,
                    channel: None,
                    strength: 0.0,
                    settings_fingerprint: op.fingerprint(),
                    push: None,
                    continues: None,
                    picture: v2_direction_host::Picture::default(),
                    thesis: None,
                },
                &book,
            );
            for msg in reader.messages.try_iter() {
                if let v2_execution_store::FlowMessage::Record(FlowRecord::Candidate(c)) = msg {
                    if let Verdict::Vetoed(rules) = c.verdict {
                        assert!(
                            rules
                                .iter()
                                .any(|(rule, _)| format!("{rule:?}") == "NetUtility")
                        );
                        vetoes += 1;
                    }
                }
            }
            assert!(!host.has_open_position());
        }
        assert!(
            vetoes > 0,
            "a sided, uncalibrated candidate must reach the independent Risk veto"
        );
    }
}
