//! TEST ONLY: bounded raw historical batches enter the unchanged production mapper.
use super::{
    HistorySupervisorStatus, Mailbox, OpenInterestHistoryPlan, OpenInterestHistorySupervisor,
};
use std::{
    sync::{
        Arc, Condvar, Mutex, RwLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{RecvTimeoutError, SyncSender, TrySendError, sync_channel},
    },
    thread,
    time::Duration,
};
use v2_market_data_binance::{
    HistoricalOpenInterestBatch as Batch, HistoricalOpenInterestRow as Row,
};
use v2_runtime_core::SharedSettingsSnapshot;

#[derive(Default)]
struct Control {
    ready: AtomicBool,
    exited: AtomicBool,
    attempted: AtomicU64,
    admitted: AtomicU64,
    dispatched: AtomicU64,
    refused: AtomicU64,
}
#[derive(Clone)]
pub(crate) struct ControlledHistoryFeed {
    expected: SharedSettingsSnapshot,
    sender: SyncSender<Batch>,
    control: Arc<Control>,
}
impl ControlledHistoryFeed {
    pub(crate) fn ready(&self) -> bool {
        self.control.ready.load(Ordering::Acquire)
    }
    pub(crate) fn exited(&self) -> bool {
        self.control.exited.load(Ordering::Acquire)
    }
    pub(crate) fn stats(&self) -> [u64; 4] {
        [
            &self.control.attempted,
            &self.control.admitted,
            &self.control.dispatched,
            &self.control.refused,
        ]
        .map(|v| v.load(Ordering::Acquire))
    }
    pub(crate) fn emit(&self, now: u64, period_end: u64) -> bool {
        let sequence = self.control.attempted.fetch_add(1, Ordering::AcqRel) + 1;
        if !self.ready() {
            self.control.refused.fetch_add(1, Ordering::AcqRel);
            return false;
        }
        let row = Row {
            symbol: self.expected.pair().as_str().into(),
            period: "5m".into(),
            open_interest_compatibility_base: 100.0 + sequence as f64,
            provider_reported_value: 20_000.0 + sequence as f64,
            period_end_us: period_end,
            request_started_us: now - 1,
            received_at_us: now,
            source_revision: self.expected.revision(),
            source_fingerprint: self.expected.fingerprint(),
            sampler_generation: 1,
            request_sequence: sequence,
        };
        let charged_bytes = std::mem::size_of::<Batch>()
            + std::mem::size_of::<Row>()
            + row.symbol.capacity()
            + row.period.capacity();
        assert!(
            charged_bytes <= 16 * 1024,
            "controlled history batch byte bound"
        );
        let batch = Batch {
            rows: vec![row].into_boxed_slice(),
            request_started_us: now - 1,
            received_at_us: now,
            source_revision: self.expected.revision(),
            source_fingerprint: self.expected.fingerprint(),
            sampler_generation: 1,
            request_sequence: sequence,
            charged_bytes,
        };
        match self.sender.try_send(batch) {
            Ok(()) => {
                self.control.admitted.fetch_add(1, Ordering::AcqRel);
                true
            }
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {
                self.control.refused.fetch_add(1, Ordering::AcqRel);
                false
            }
        }
    }
}
impl OpenInterestHistorySupervisor {
    pub(crate) fn controlled_for_test(
        expected: SharedSettingsSnapshot,
    ) -> Result<(Self, ControlledHistoryFeed), String> {
        let mailbox = Arc::new(Mailbox {
            latest: Mutex::new(None),
            wake: Condvar::new(),
        });
        let running = Arc::new(AtomicBool::new(true));
        let status = Arc::new(RwLock::new(HistorySupervisorStatus::default()));
        let control = Arc::new(Control::default());
        let (sender, receiver) = sync_channel::<Batch>(32);
        let feed = ControlledHistoryFeed {
            expected: expected.clone(),
            sender,
            control: control.clone(),
        };
        let (worker_mailbox, worker_running, worker_status) =
            (mailbox.clone(), running.clone(), status.clone());
        let join = thread::Builder::new()
            .name("v2-test-history-output".into())
            .spawn(move || {
                let mut target: Option<OpenInterestHistoryPlan> = None;
                while worker_running.load(Ordering::Acquire) {
                    if let Some(plan) = worker_mailbox.latest.lock().unwrap().take() {
                        let enabled = plan
                            .settings
                            .candidate()
                            .observation_policy
                            .historical_open_interest_sampler;
                        if enabled {
                            assert!(Arc::ptr_eq(&plan.settings, &expected));
                        }
                        *worker_status.write().unwrap() = HistorySupervisorStatus {
                            enabled,
                            generation: 1,
                            settings: Some(plan.settings.clone()),
                            ..HistorySupervisorStatus::default()
                        };
                        control
                            .ready
                            .store(enabled && plan.ingress.is_some(), Ordering::Release);
                        target = Some(plan);
                    }
                    match receiver.recv_timeout(Duration::from_millis(1)) {
                        Ok(batch) => {
                            let plan = target
                                .as_ref()
                                .expect("history plan before controlled delivery");
                            assert!(Arc::ptr_eq(&plan.settings, &expected));
                            assert_eq!(batch.rows.len(), 1);
                            assert!(batch.charged_bytes <= 16 * 1024);
                            super::transport::publish_batch(batch, plan);
                            control.dispatched.fetch_add(1, Ordering::AcqRel);
                            worker_status.write().unwrap().requests += 1;
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
                assert!(
                    receiver.try_recv().is_err(),
                    "unconsumed controlled history batch"
                );
                control.ready.store(false, Ordering::Release);
                control.exited.store(true, Ordering::Release);
            })
            .map_err(|e| e.to_string())?;
        Ok((
            Self {
                mailbox,
                running,
                join: Mutex::new(Some(join)),
                status,
            },
            feed,
        ))
    }
}
