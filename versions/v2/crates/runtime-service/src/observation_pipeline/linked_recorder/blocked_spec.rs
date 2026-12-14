//! TEST ONLY: scoped reuse of the existing native worker gate; never a FIFO.
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, SyncSender, sync_channel},
    },
};
use v2_market_dataset::{
    BaseCaptureRunId, ObservationRecorderSet, ObservationRecorderStatus, RecorderTestGate,
};
use v2_market_observation::ObservationFamily as F;
use v2_runtime_core::SharedSettingsSnapshot;
struct Context {
    root: PathBuf,
    settings: SharedSettingsSnapshot,
    send: SyncSender<ReleaseGate>,
    used: AtomicBool,
    final_status: Mutex<Option<(bool, Vec<ObservationRecorderStatus>)>>,
    live: Mutex<Weak<ObservationRecorderSet>>,
}
struct ReleaseGate(Option<RecorderTestGate>);
impl Drop for ReleaseGate {
    fn drop(&mut self) {
        if let Some(gate) = self.0.take() {
            gate.release();
        }
    }
}
static CONTEXT: OnceLock<Context> = OnceLock::new();
pub(crate) struct Control {
    receive: Receiver<ReleaseGate>,
    held: Option<ReleaseGate>,
}
pub(crate) fn install(root: PathBuf, settings: SharedSettingsSnapshot) -> Control {
    let owned = PathBuf::from(std::env::var_os("V2_JOINT_PROOF_ROOT").unwrap());
    assert!(owned.is_absolute() && owned.is_dir() && !owned.is_symlink());
    assert_eq!(root, owned.join("companion"));
    let (send, receive) = sync_channel(1);
    assert!(
        CONTEXT
            .set(Context {
                root,
                settings,
                send,
                used: AtomicBool::new(false),
                final_status: Mutex::new(None),
                live: Mutex::new(Weak::new()),
            })
            .is_ok()
    );
    Control {
        receive,
        held: None,
    }
}
pub(super) fn start(
    root: &Path,
    settings: &SharedSettingsSnapshot,
    base: &BaseCaptureRunId,
) -> Option<Result<ObservationRecorderSet, String>> {
    let c = CONTEXT.get()?;
    if root != c.root || !Arc::ptr_eq(settings, &c.settings) {
        return None;
    }
    if c.used.swap(true, Ordering::AcqRel) {
        return Some(Err("duplicate scoped recorder start".into()));
    }
    Some(
        ObservationRecorderSet::start_with_blocked_family(
            root.to_path_buf(),
            settings.clone(),
            base.clone(),
            settings.candidate().dataset_policy.segment_rows,
            settings.candidate().dataset_policy.retention_segments,
            F::ExecutedTrade,
        )
        .and_then(
            |(set, gate)| match c.send.try_send(ReleaseGate(Some(gate))) {
                Ok(()) => Ok(set),
                Err(error) => {
                    let (std::sync::mpsc::TrySendError::Full(gate)
                    | std::sync::mpsc::TrySendError::Disconnected(gate)) = error;
                    drop(gate);
                    drop(set);
                    Err("scoped gate receiver was retired".into())
                }
            },
        ),
    )
}
impl Control {
    pub(crate) fn receive(&mut self) {
        self.held = Some(
            self.receive
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap(),
        );
    }
    pub(crate) fn release(&mut self) {
        if let Some(gate) = self.held.take() {
            drop(gate);
        }
        while let Ok(gate) = self.receive.try_recv() {
            drop(gate);
        }
    }
    pub(crate) fn live_status(&self) -> Vec<ObservationRecorderStatus> {
        let c = CONTEXT.get().unwrap();
        let recorder = c
            .live
            .lock()
            .unwrap()
            .upgrade()
            .expect("actual live recorder");
        F::ALL.into_iter().map(|f| recorder.status(f)).collect()
    }
    pub(crate) fn final_status(&self) -> (bool, Vec<ObservationRecorderStatus>) {
        CONTEXT
            .get()
            .unwrap()
            .final_status
            .lock()
            .unwrap()
            .clone()
            .expect("actual final close status")
    }
}
pub(crate) fn publish_live(set: &Arc<ObservationRecorderSet>) {
    let Some(c) = CONTEXT.get() else { return };
    if Arc::ptr_eq(set.settings_snapshot(), &c.settings) {
        *c.live.lock().unwrap() = Arc::downgrade(set);
    }
}
impl Drop for Control {
    fn drop(&mut self) {
        self.release();
    }
}
pub(crate) fn record_closed(set: &ObservationRecorderSet, ok: bool) {
    let Some(c) = CONTEXT.get() else { return };
    if !Arc::ptr_eq(set.settings_snapshot(), &c.settings) || !set.shutdown_complete() {
        return;
    }
    let mut last = c.final_status.lock().unwrap();
    if last.is_none() {
        *last = Some((ok, F::ALL.into_iter().map(|f| set.status(f)).collect()));
    }
}

/// Failure-only provisional scalar read; contention never establishes writer failure.
pub(crate) fn try_live_status(family: F) -> Option<ObservationRecorderStatus> {
    let c = CONTEXT.get()?;
    let recorder = {
        let live = c.live.try_lock().ok()?;
        live.upgrade()?
    };
    let status = recorder.status(family);
    drop(recorder);
    Some(status)
}
