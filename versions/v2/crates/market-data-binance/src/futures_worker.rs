use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{RecvTimeoutError, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

use serde_json::json;
use tungstenite::Message;
use v2_runtime_core::{InstrumentGrid, MarketEvent};

use crate::{
    AdapterConfig, AdapterTelemetry, AggregateTradeCompanionDisposition, FuturesStreamRoute,
    ParsedFuturesEvent, PublicationAdmission, SourceGenerationClock, SourceProvenanceAuthority,
    aggregate_trade::parse_buffered_event, event_matches_symbol,
    futures_stream::start_socket_reader, now_us, publish_futures_event, record_admitted_depth,
    record_rejected_event, unique_stream_names,
};

pub(crate) use crate::futures_failure::Failure;
use crate::stream_watch::StreamWatch;
use transport::{StreamLiveness, fetch_snapshot, instrument_grid};
pub(crate) use transport::{connect_bounded, set_stream_read_timeout};

#[path = "futures_transport.rs"]
mod transport;

pub(crate) fn run_worker(
    config: AdapterConfig,
    sender: SyncSender<ParsedFuturesEvent>,
    stop: Arc<AtomicBool>,
    telemetry: Arc<AdapterTelemetry>,
    generation_clock: SourceGenerationClock,
    provenance: SourceProvenanceAuthority,
) {
    // The grid persists across reconnects and, when known, across generations.
    let mut grid = config.known_grid;
    run_recovery_attempts_with_clock(
        &config,
        &stop,
        &telemetry,
        &generation_clock,
        |source_generation| {
            connect_and_stream(
                &config,
                &sender,
                &stop,
                &telemetry,
                source_generation,
                &provenance,
                &mut grid,
            )
        },
    );
}

#[cfg(test)]
pub(crate) fn run_recovery_attempts<F>(
    config: &AdapterConfig,
    stop: &AtomicBool,
    telemetry: &AdapterTelemetry,
    attempt: F,
) where
    F: FnMut(u64) -> Result<(), Failure>,
{
    let generation_clock = SourceGenerationClock::with_floor(config.generation_floor);
    run_recovery_attempts_with_clock(config, stop, telemetry, &generation_clock, attempt);
}

pub(crate) fn run_recovery_attempts_with_clock<F>(
    config: &AdapterConfig,
    stop: &AtomicBool,
    telemetry: &AdapterTelemetry,
    generation_clock: &SourceGenerationClock,
    mut attempt: F,
) where
    F: FnMut(u64) -> Result<(), Failure>,
{
    let mut attempts = 0_u32;
    while !stop.load(Ordering::Acquire) && attempts <= config.reconnect_limit {
        let source_generation = generation_clock.next_after(config.generation_floor);
        telemetry
            .source_generation
            .store(source_generation, Ordering::Release);
        telemetry
            .recovery_started_us
            .store(now_us(), Ordering::Relaxed);
        match attempt(source_generation) {
            Ok(()) => break,
            Err(failure) => {
                // An attempt that bootstrapped before failing restores the budget,
                // so only consecutive failed bootstraps can retire the worker.
                if telemetry.recovery_started_us.load(Ordering::Relaxed) == 0 {
                    attempts = 0;
                }
                attempts += 1;
                record_failure(telemetry, &failure);
                if attempts > config.reconnect_limit {
                    telemetry.retries_exhausted.store(true, Ordering::Release);
                    break;
                }
                thread::sleep(config.reconnect_backoff.saturating_mul(attempts));
            }
        }
    }
}

fn record_failure(telemetry: &AdapterTelemetry, failure: &Failure) {
    telemetry.record_recovery(failure.code(), failure.detail());
    telemetry.record_loss_boundary(failure.code(), failure.sequence_bearing);
    telemetry.reconnects.fetch_add(1, Ordering::Relaxed);
}

fn connect_and_stream(
    config: &AdapterConfig,
    sender: &SyncSender<ParsedFuturesEvent>,
    stop: &Arc<AtomicBool>,
    telemetry: &AdapterTelemetry,
    source_generation: u64,
    provenance: &SourceProvenanceAuthority,
    cached_grid: &mut Option<InstrumentGrid>,
) -> Result<(), Failure> {
    let grid = instrument_grid(config, cached_grid).map_err(Failure::snapshot)?;
    let mut socket = connect_bounded(&config.endpoint, config.transport_timeout)?;
    let params = unique_stream_names(&config.subscriptions, &config.symbol);
    socket
        .send(Message::Text(
            json!({"method":"SUBSCRIBE","params":params,"id":1}).to_string(),
        ))
        .map_err(|error| Failure::transport(error.to_string()))?;
    transport::set_stream_read_timeout(&mut socket, config.stream_idle_limit)?;
    let messages = start_socket_reader(
        socket,
        config.channel_capacity,
        Arc::clone(stop),
        provenance.clone(),
    );
    if config.route == FuturesStreamRoute::Market {
        telemetry.recovery_started_us.store(0, Ordering::Relaxed);
        telemetry.recovery_cause.store(0, Ordering::Relaxed);
    }
    let mut last_sequence = None;
    let mut awaiting_snapshot_overlap = config.route == FuturesStreamRoute::Public;
    if config.route == FuturesStreamRoute::Public {
        let snapshot =
            fetch_snapshot(config, source_generation, cached_grid).map_err(Failure::snapshot)?;
        admit_depth(
            sender,
            MarketEvent::DepthSnapshot(snapshot.clone()),
            telemetry,
        )?;
        last_sequence = Some(snapshot.last_update_id);
        telemetry
            .last_final_update_id
            .store(snapshot.last_update_id, Ordering::Release);
        telemetry.recovery_started_us.store(0, Ordering::Relaxed);
        telemetry.recovery_cause.store(0, Ordering::Relaxed);
    }
    let mut liveness = StreamLiveness::new(config.stream_idle_limit);
    let mut streams = StreamWatch::new(
        &config.stream_silence,
        &config.subscriptions,
        &config.symbol,
        Instant::now(),
    );
    while !stop.load(Ordering::Acquire) {
        let (message, frame_provenance) = match messages.recv_timeout(Duration::from_millis(100)) {
            Ok(Ok(message)) => message,
            Ok(Err(error)) => return Err(error),
            Err(RecvTimeoutError::Timeout) => {
                liveness.check()?;
                streams.check(Instant::now())?;
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => {
                return Err(Failure::transport("socket reader disconnected".to_owned()));
            }
        };
        liveness.observe();
        streams.check(Instant::now())?;
        if let Message::Text(text) = message {
            let parsed = parse_buffered_event(
                &text,
                now_us(),
                config,
                source_generation,
                grid,
                frame_provenance,
            );
            let event = match parsed {
                Ok(value) => value,
                Err(error) => {
                    telemetry.parse_errors.fetch_add(1, Ordering::Relaxed);
                    return Err(Failure::parse(error));
                }
            };
            if let Some(event) = event {
                streams.observe(&event.event, Instant::now());
                if !event_matches_symbol(&event.event, &config.symbol) {
                    record_rejected_event(telemetry, &event.event);
                    return Err(Failure::sequence(
                        "event symbol differs from configured symbol",
                    ));
                }
                if let MarketEvent::Depth(delta) = &event.event {
                    let first_update_id = delta.first_update_id;
                    let final_update_id = delta.final_update_id;
                    let previous_final_update_id = delta.previous_final_update_id;
                    let current_sequence = last_sequence.unwrap_or_default();
                    if final_update_id < current_sequence
                        || (!awaiting_snapshot_overlap && final_update_id == current_sequence)
                    {
                        continue;
                    }
                    if !depth_sequence_admitted(
                        current_sequence,
                        awaiting_snapshot_overlap,
                        first_update_id,
                        final_update_id,
                        previous_final_update_id,
                    ) {
                        record_rejected_event(telemetry, &event.event);
                        return Err(Failure::sequence("U/u/pu continuity failure"));
                    }
                    admit_parsed(sender, event, telemetry)?;
                    awaiting_snapshot_overlap = false;
                    last_sequence = Some(final_update_id);
                    record_admitted_depth(
                        telemetry,
                        first_update_id,
                        final_update_id,
                        previous_final_update_id,
                    );
                    continue;
                }
                match publish_futures_event(sender, event, telemetry) {
                    PublicationAdmission::Accepted => {}
                    PublicationAdmission::Full => {
                        // Non-depth evidence may be dropped, but this cannot move a depth cursor.
                    }
                    PublicationAdmission::Disconnected => {
                        return Err(Failure::disconnected());
                    }
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn depth_sequence_admitted(
    current_sequence: u64,
    awaiting_snapshot_overlap: bool,
    first_update_id: u64,
    final_update_id: u64,
    previous_final_update_id: Option<u64>,
) -> bool {
    if awaiting_snapshot_overlap {
        first_update_id <= current_sequence && final_update_id >= current_sequence
    } else {
        final_update_id > current_sequence && previous_final_update_id == Some(current_sequence)
    }
}

pub(crate) fn admit_depth(
    sender: &SyncSender<ParsedFuturesEvent>,
    event: MarketEvent,
    telemetry: &AdapterTelemetry,
) -> Result<(), Failure> {
    let event = ParsedFuturesEvent {
        source_time: None,
        mark: None,
        event,
        companion: AggregateTradeCompanionDisposition::NotApplicable,
        liquidation: None,
    };
    admit_parsed(sender, event, telemetry)
}

fn admit_parsed(
    sender: &SyncSender<ParsedFuturesEvent>,
    event: ParsedFuturesEvent,
    telemetry: &AdapterTelemetry,
) -> Result<(), Failure> {
    match publish_futures_event(sender, event, telemetry) {
        PublicationAdmission::Accepted => Ok(()),
        PublicationAdmission::Full => Err(Failure::full()),
        PublicationAdmission::Disconnected => Err(Failure::depth_disconnected()),
    }
}

#[cfg(test)]
#[path = "futures_liveness_spec.rs"]
mod liveness_spec;

#[cfg(test)]
#[path = "futures_grid_spec.rs"]
mod grid_spec;
