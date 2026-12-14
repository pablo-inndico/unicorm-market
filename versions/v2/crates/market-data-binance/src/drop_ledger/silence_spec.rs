//! Each restart caused by a silent stream is counted under that stream.
use std::time::{Duration, Instant};

use super::{SilenceLedger, SilenceRestarts};
use crate::spot_watch::SpotWatch;
use crate::stream_watch::StreamWatch;
use crate::{AdapterTelemetry, SpotSilenceLimits, StreamSilenceLimits, Subscription};

/// The failure a futures route reports when only `stream` has a limit and
/// stayed silent past it.
fn futures_silence(stream: Subscription) -> String {
    let limit = Some(Duration::from_millis(10));
    let limits = match stream {
        Subscription::Depth => StreamSilenceLimits {
            depth: limit,
            ..StreamSilenceLimits::NONE
        },
        Subscription::Trades => StreamSilenceLimits {
            trades: limit,
            ..StreamSilenceLimits::NONE
        },
        Subscription::Liquidations => StreamSilenceLimits {
            liquidations: limit,
            ..StreamSilenceLimits::NONE
        },
        _ => StreamSilenceLimits {
            mark_price: limit,
            ..StreamSilenceLimits::NONE
        },
    };
    let start = Instant::now();
    let watch = StreamWatch::new(&limits, &[stream], "BTCUSDT", start);
    let failure = watch.check(start + Duration::from_millis(11)).unwrap_err();
    failure.detail().to_owned()
}

fn spot_silence(limits: SpotSilenceLimits) -> String {
    let start = Instant::now();
    let watch = SpotWatch::new(limits, "BTCUSDT", start);
    let failure = watch.check(start + Duration::from_millis(11)).unwrap_err();
    failure.detail().to_owned()
}

#[test]
fn a_restart_is_counted_under_the_stream_whose_silence_caused_it() {
    let ledger = SilenceLedger::default();
    let limit = Some(Duration::from_millis(10));
    ledger.note(&futures_silence(Subscription::Trades));
    ledger.note(&futures_silence(Subscription::Trades));
    ledger.note(&futures_silence(Subscription::Depth));
    ledger.note(&futures_silence(Subscription::MarkPrice));
    ledger.note(&futures_silence(Subscription::Funding));
    ledger.note(&futures_silence(Subscription::Liquidations));
    ledger.note(&spot_silence(SpotSilenceLimits {
        book: limit,
        trades: None,
    }));
    ledger.note(&spot_silence(SpotSilenceLimits {
        book: None,
        trades: limit,
    }));
    // The whole socket silent, as the route idle bound words it.
    ledger.note("stream silent for more than 5000 ms");
    // Anything else is not a silence.
    ledger.note("socket reader disconnected");
    ledger.note("depth admission queue full");
    let expected = SilenceRestarts {
        depth: 1,
        trades: 3,
        mark_price: 2,
        liquidations: 1,
        book_ticker: 1,
        route_idle: 1,
    };
    assert_eq!(ledger.snapshot(), expected);
}

#[test]
fn a_recorded_recovery_reaches_the_ledger_of_the_adapter() {
    let telemetry = AdapterTelemetry::default();
    telemetry.record_recovery(1, &futures_silence(Subscription::Trades));
    telemetry.record_recovery(1, "socket reader disconnected");
    let counted = telemetry.dropped.silences.snapshot();
    assert_eq!(
        counted,
        SilenceRestarts {
            trades: 1,
            ..SilenceRestarts::default()
        }
    );
}

#[test]
fn a_monitor_tells_the_health_of_the_worker_from_its_counters() {
    use std::sync::Arc;
    use std::sync::atomic::Ordering;

    use super::{AdapterMonitor, RouteHealth};
    let telemetry = Arc::new(AdapterTelemetry::default());
    let monitor = AdapterMonitor(Arc::clone(&telemetry));
    assert_eq!(monitor.health(), RouteHealth::Running);
    telemetry.record_recovery(1, "socket reader disconnected");
    telemetry.reconnects.fetch_add(2, Ordering::Relaxed);
    let RouteHealth::Recovering { cause, detail } = monitor.health() else {
        panic!("{:?}", monitor.health())
    };
    assert!(!cause.is_empty());
    assert_eq!(detail.as_deref(), Some("socket reader disconnected"));
    assert_eq!(monitor.reconnects(), 2);
    telemetry.retries_exhausted.store(true, Ordering::Release);
    assert_eq!(monitor.health(), RouteHealth::Dead);
}

#[test]
fn a_monitor_of_no_adapter_reads_zero_everywhere() {
    use super::{AdapterMonitor, RouteHealth};
    let idle = AdapterMonitor::idle();
    assert_eq!(idle.health(), RouteHealth::Running);
    assert_eq!(idle.reconnects(), 0);
    assert_eq!(idle.silence_restarts(), SilenceRestarts::default());
    assert_eq!(idle.drops().total(), 0);
}
