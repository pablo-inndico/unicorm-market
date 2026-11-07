use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

use reqwest::StatusCode;
use v2_runtime_core::{LatencyDistribution, LatencyWindow, MarketEvent};

use crate::{
    OpenInterestConfig, OpenInterestStatus, SourceProvenance, SourceProvenanceAuthority, now_us,
    parse_open_interest,
};

pub struct OpenInterestPoller {
    receiver: Receiver<MarketEvent>,
    stop: Arc<AtomicBool>,
    provenance: SourceProvenanceAuthority,
    status: Arc<Mutex<OpenInterestStatus>>,
    depth: Arc<AtomicU64>,
    high_water: Arc<AtomicU64>,
    capacity: usize,
}

impl OpenInterestPoller {
    pub fn start(config: OpenInterestConfig) -> Result<Self, String> {
        let provenance =
            SourceProvenanceAuthority::new(config.source_revision, config.source_fingerprint);
        Self::start_with_provenance_authority(config, provenance)
    }

    /// Start with the Settings identity authority shared by runtime sources.
    pub fn start_with_provenance_authority(
        config: OpenInterestConfig,
        provenance: SourceProvenanceAuthority,
    ) -> Result<Self, String> {
        if config.symbol.trim().is_empty()
            || config.channel_capacity == 0
            || config.cadence.is_zero()
        {
            return Err("invalid open-interest configuration".to_owned());
        }
        if provenance.load()
            != SourceProvenance::new(config.source_revision, config.source_fingerprint)
        {
            return Err("open-interest provenance differs from configuration".to_owned());
        }
        let (sender, receiver) = mpsc::sync_channel(config.channel_capacity);
        let stop = Arc::new(AtomicBool::new(false));
        let status = Arc::new(Mutex::new(OpenInterestStatus {
            channel_capacity: config.channel_capacity,
            ..OpenInterestStatus::default()
        }));
        let depth = Arc::new(AtomicU64::new(0));
        let high_water = Arc::new(AtomicU64::new(0));
        let worker_stop = Arc::clone(&stop);
        let worker_status = Arc::clone(&status);
        let worker_depth = Arc::clone(&depth);
        let worker_high_water = Arc::clone(&high_water);
        let worker_provenance = provenance.clone();
        let capacity = config.channel_capacity;
        thread::Builder::new()
            .name("v2-open-interest-poller".to_owned())
            .spawn(move || {
                run(
                    config,
                    sender,
                    worker_stop,
                    worker_status,
                    worker_depth,
                    worker_high_water,
                    worker_provenance,
                );
            })
            .map_err(|error| format!("cannot start open-interest worker: {error}"))?;
        Ok(Self {
            receiver,
            stop,
            provenance,
            status,
            depth,
            high_water,
            capacity,
        })
    }

    pub fn poll(&self) -> Result<Option<MarketEvent>, String> {
        match self.receiver.try_recv() {
            Ok(event) => {
                self.depth.fetch_sub(1, Ordering::Relaxed);
                Ok(Some(event))
            }
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err("open-interest worker disconnected".to_owned()),
        }
    }

    #[must_use]
    pub fn status(&self) -> OpenInterestStatus {
        let mut status = self
            .status
            .lock()
            .map_or_else(|_| OpenInterestStatus::default(), |value| value.clone());
        status.channel_capacity = self.capacity;
        status.channel_depth = self.depth.load(Ordering::Relaxed) as usize;
        status.channel_high_water = self.high_water.load(Ordering::Relaxed) as usize;
        status
    }

    #[must_use]
    pub fn source_provenance(&self) -> SourceProvenance {
        self.provenance.load()
    }
}

impl Drop for OpenInterestPoller {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

fn run(
    config: OpenInterestConfig,
    sender: mpsc::SyncSender<MarketEvent>,
    stop: Arc<AtomicBool>,
    status: Arc<Mutex<OpenInterestStatus>>,
    depth: Arc<AtomicU64>,
    high_water: Arc<AtomicU64>,
    provenance: SourceProvenanceAuthority,
) {
    let client = reqwest::blocking::Client::new();
    let mut sample_id = 0;
    let mut failures = 0;
    let mut previous_sample_us = None;
    let mut request_latency = LatencyWindow::new(512);
    while !stop.load(Ordering::Acquire) {
        let started = Instant::now();
        let response = client
            .get(&config.endpoint)
            .query(&[("symbol", &config.symbol)])
            .send();
        request_latency.observe(started.elapsed().as_micros() as u64);
        update_request_latency(&status, request_latency.distribution());
        let received_us = now_us();
        let wait = match response {
            Ok(response) if response.status() == StatusCode::TOO_MANY_REQUESTS => {
                failures += 1;
                update_rate_limit(
                    &status,
                    bounded_backoff(config.cadence, failures, config.maximum_backoff),
                );
                bounded_backoff(config.cadence, failures, config.maximum_backoff)
            }
            Ok(response) => match response.error_for_status().and_then(|value| value.text()) {
                Ok(payload) => {
                    sample_id += 1;
                    let observed =
                        previous_sample_us.map(|previous| received_us.saturating_sub(previous));
                    previous_sample_us = Some(received_us);
                    match parse_sample_with_provenance(
                        &payload,
                        received_us,
                        sample_id,
                        config.cadence.as_micros() as u64,
                        observed,
                        false,
                        &provenance,
                    ) {
                        Ok(event) => {
                            failures = 0;
                            let dropped = publish_sample(
                                &sender,
                                event,
                                &depth,
                                &high_water,
                                config.channel_capacity,
                            );
                            update_sample(&status, received_us, observed, dropped);
                        }
                        Err(error) => update_failure(&status, error),
                    }
                    config.cadence
                }
                Err(error) => {
                    failures += 1;
                    update_failure(&status, error.to_string());
                    bounded_backoff(config.cadence, failures, config.maximum_backoff)
                }
            },
            Err(error) => {
                failures += 1;
                update_failure(&status, error.to_string());
                bounded_backoff(config.cadence, failures, config.maximum_backoff)
            }
        };
        sleep_interruptibly(&stop, wait);
    }
}

pub(crate) fn parse_sample_with_provenance(
    payload: &str,
    received_time_us: u64,
    sample_id: u64,
    requested_cadence_us: u64,
    observed_cadence_us: Option<u64>,
    rate_limited: bool,
    provenance: &SourceProvenanceAuthority,
) -> Result<MarketEvent, String> {
    let provenance = provenance.load();
    parse_open_interest(
        payload,
        received_time_us,
        sample_id,
        requested_cadence_us,
        observed_cadence_us,
        provenance.source_revision,
        provenance.source_fingerprint,
        rate_limited,
    )
}

fn publish_sample(
    sender: &mpsc::SyncSender<MarketEvent>,
    event: MarketEvent,
    depth: &AtomicU64,
    high_water: &AtomicU64,
    capacity: usize,
) -> bool {
    let reserved_depth = depth.fetch_add(1, Ordering::Relaxed) + 1;
    if sender.try_send(event).is_ok() {
        high_water.fetch_max(reserved_depth.min(capacity as u64), Ordering::Relaxed);
        false
    } else {
        depth.fetch_sub(1, Ordering::Relaxed);
        true
    }
}

#[must_use]
pub fn bounded_backoff(base: Duration, attempt: u32, maximum: Duration) -> Duration {
    base.saturating_mul(attempt.max(1)).min(maximum)
}

fn update_sample(
    status: &Mutex<OpenInterestStatus>,
    now_us: u64,
    cadence: Option<u64>,
    dropped: bool,
) {
    if let Ok(mut status) = status.lock() {
        status.samples += 1;
        status.drops += u64::from(dropped);
        status.last_sample_us = now_us;
        status.last_observed_cadence_us = cadence;
        status.backoff_us = 0;
        status.unavailable_reason = None;
    }
}

fn update_rate_limit(status: &Mutex<OpenInterestStatus>, backoff: Duration) {
    if let Ok(mut status) = status.lock() {
        status.rate_limits += 1;
        status.backoff_us = backoff.as_micros() as u64;
        status.unavailable_reason = Some("rate limited; bounded backoff active".to_owned());
    }
}

fn update_failure(status: &Mutex<OpenInterestStatus>, reason: String) {
    if let Ok(mut status) = status.lock() {
        status.failures += 1;
        status.unavailable_reason = Some(reason);
    }
}

fn update_request_latency(
    status: &Mutex<OpenInterestStatus>,
    request_latency: LatencyDistribution,
) {
    if let Ok(mut status) = status.lock() {
        status.request_latency = request_latency;
    }
}

fn sleep_interruptibly(stop: &AtomicBool, duration: Duration) {
    let step = Duration::from_millis(100);
    let mut remaining = duration;
    while !stop.load(Ordering::Acquire) && !remaining.is_zero() {
        let current = remaining.min(step);
        thread::sleep(current);
        remaining = remaining.saturating_sub(current);
    }
}

#[cfg(test)]
#[path = "open_interest_spec.rs"]
mod spec;
