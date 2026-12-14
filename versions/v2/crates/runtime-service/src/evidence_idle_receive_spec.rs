//! Controlled receive and native idle-cache regressions; no exchange connection.
use super::*;
use crate::evidence_pipeline::{EvidencePipelineCommand, EvidenceWorkItem, QueuedEvidenceWorkItem};
use crate::evidence_pipeline_worker::{
    EvidenceWorkerContext, new_publication, run_evidence_worker,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use v2_runtime_core::{
    BookDepth, BookValidity, ContextAggregator, EvidenceSnapshot, LatencyWindow, MarketEvent,
    MarketStateSnapshot, SettingsCandidate, SettingsPort,
};

#[test]
fn queued_command_does_not_run_an_idle_refresh() {
    let (sender, receiver) = mpsc::channel();
    sender.send(7).unwrap();
    assert_eq!(
        receive(&receiver, || panic!("ready command triggered idle refresh")),
        Ok(7)
    );
}
#[test]
fn disconnection_does_not_run_an_idle_refresh() {
    let (sender, receiver) = mpsc::channel::<u8>();
    drop(sender);
    assert!(receive(&receiver, || panic!("disconnect triggered idle refresh")).is_err());
}
#[test]
fn idle_receive_refreshes_without_a_synthetic_external_command() {
    let (sender, receiver) = mpsc::channel();
    let wake = sender.clone();
    let count = Arc::new(AtomicU64::new(0));
    let worker_count = count.clone();
    let (done, result) = mpsc::channel();
    let worker = thread::spawn(move || {
        let value = receive(&receiver, || {
            worker_count.fetch_add(1, Ordering::Relaxed);
            wake.send(7).unwrap();
        });
        done.send(value).unwrap();
    });
    let observed = result.recv_timeout(Duration::from_micros(2_000_000));
    let _ = sender.send(99); // Always release the baseline blocked receive before RED.
    drop(sender);
    worker.join().unwrap();
    assert_eq!(observed, Ok(Ok(7)), "idle metadata callback never ran");
    assert_eq!(count.load(Ordering::Acquire), 1);
}

struct OwnedWorker {
    command: Option<mpsc::SyncSender<EvidencePipelineCommand>>,
    loss: Option<crate::evidence_loss::LossSender>,
    worker: Option<JoinHandle<()>>,
    root: PathBuf,
}
impl OwnedWorker {
    fn stop(&mut self) {
        drop(self.command.take());
        drop(self.loss.take());
        if let Some(worker) = self.worker.take() {
            let result = worker.join();
            if !thread::panicking() {
                result.unwrap();
            }
        }
    }
}
impl Drop for OwnedWorker {
    fn drop(&mut self) {
        self.stop();
        let _ = fs::remove_dir_all(&self.root);
    }
}
fn until(mut predicate: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_micros(2_000_000);
    loop {
        if predicate() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_micros(1000));
    }
}
fn published_rows(root: &Path) -> u64 {
    fs::read_dir(root).unwrap().filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().ends_with(".manifest.json"))
        .map(|e| serde_json::from_slice::<serde_json::Value>(&fs::read(e.path()).unwrap()).unwrap()["row_count"].as_u64().unwrap())
        .sum()
}
#[test]
fn native_idle_cache_refreshes_without_inventing_evidence_or_processing_samples() {
    let root = std::env::temp_dir().join(format!("v2-idle-status-native-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.dataset_policy.enabled = true;
    candidate.dataset_policy.segment_rows = 1;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    let latest = Arc::new(RwLock::new(EvidenceSnapshot::unavailable()));
    let processing = Arc::new(Mutex::new(LatencyWindow::new(16)));
    let status = Arc::new(RwLock::new(
        crate::evidence_recorder::empty_recorder_status(),
    ));
    let (command, receiver) = mpsc::sync_channel(8);
    let (loss, loss_receiver) = crate::evidence_loss::loss_channel(8);
    let context = EvidenceWorkerContext {
        receiver,
        loss_receiver,
        latest: latest.clone(),
        depth: Arc::new(AtomicU64::new(1)),
        processing: processing.clone(),
        loss_overflows: Arc::new(AtomicU64::new(0)),
        recorder_status: new_publication(status.clone()),
        dataset_root: root.clone(),
    };
    let worker = thread::spawn(move || run_evidence_worker(context));
    let mut owned = OwnedWorker {
        command: Some(command),
        loss: Some(loss),
        worker: Some(worker),
        root,
    };
    let item = EvidenceWorkItem {
        event: MarketEvent::Depth(v2_runtime_core::DepthDelta {
            symbol: "BTCUSDT".into(),
            first_update_id: 1,
            final_update_id: 1,
            previous_final_update_id: Some(0),
            source_generation: 1,
            grid: v2_runtime_core::InstrumentGrid::decimal_atoms(),
            bids: Vec::new(),
            asks: Vec::new(),
            exchange_time_us: 1,
            received_time_us: 2,
        }),
        market: MarketStateSnapshot {
            symbol: "BTCUSDT".into(),
            depth: BookDepth::L5,
            validity: BookValidity::Valid,
            last_update_id: 1,
            last_exchange_time_us: 1,
            update_count: 1,
            ..MarketStateSnapshot::default()
        },
        context: ContextAggregator::from_settings(Some(settings.clone())).snapshot(),
        settings: settings.clone(),
    };
    owned
        .command
        .as_ref()
        .unwrap()
        .send(EvidencePipelineCommand::Market(QueuedEvidenceWorkItem {
            #[cfg(feature = "direction-measure")]
            direction_eligible: true,
            item,
            handed_off_at: Instant::now(),
        }))
        .unwrap();
    assert!(
        until(|| latest.read().unwrap().revision > 0),
        "single input not processed"
    );
    let before = latest.read().unwrap().clone();
    let before_count = processing.lock().unwrap().summary().count;
    let capture = status.read().unwrap().capture_run_id.clone();
    assert!(!capture.is_empty());
    let run = owned.root.join(&capture);
    assert!(
        until(|| published_rows(&run) == 2),
        "two native rows not published before close"
    );
    {
        let mut cached = status.write().unwrap();
        cached.queue.depth = cached.queue.capacity.max(1); // Controlled stale publication.
    }
    let refreshed = until(|| {
        let cached = status.read().unwrap();
        cached.queue.depth == 0 && cached.records == 2
    });
    let after = status.read().unwrap().clone();
    owned.stop(); // Native evidence and recorder workers joined before root cleanup.
    assert!(run.join("run.complete.json").is_file());
    assert!(!run.join("run.active").exists());
    assert_eq!(
        *latest.read().unwrap(),
        before,
        "idle refresh invented evidence freshness"
    );
    assert_eq!(processing.lock().unwrap().summary().count, before_count);
    assert_eq!(before_count, 1);
    assert_eq!(
        (after.source_revision, after.source_fingerprint),
        (settings.revision(), settings.fingerprint())
    );
    assert!(after.last_error.is_none());
    println!(
        "IDLE_NATIVE rows_before_close=2 refreshed={refreshed} cached_depth={} records={} evidence_revision={} processing_count={before_count} native_joined=true",
        after.queue.depth, after.records, before.revision
    );
    assert!(
        refreshed,
        "native recorder drained but idle cache stayed pending"
    );
}
