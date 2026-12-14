//! The canonical depth route must recover inside the study's native watchdog.
//!
//! Worst single recovery after the last depth message, with the adapter's own
//! transport constants: the idle bound detects silence (plus one 100 ms
//! receive turn), one reconnect backoff, then TCP connect, WebSocket handshake
//! and the REST snapshot, each bounded by the transport timeout (the
//! instrument grid is reused inside one adapter and seeded into a new depth
//! generation from the canonical book). The next accepted native
//! reference then waits at most one decision cadence. A recovery that can
//! take longer than the watchdog turns one ordinary reconnect into a censored
//! outage episode (`outage_budget`), which spends the study's outage budget.
use super::sampled_worker::NATIVE_WATCHDOG_US;
use std::time::Duration;
use v2_market_data_binance::AdapterConfig;

const RECEIVE_TURN: Duration = Duration::from_millis(100);
const DECISION_CADENCE: Duration = Duration::from_secs(5);

#[test]
fn one_worst_case_depth_recovery_fits_inside_the_native_watchdog() {
    let config = AdapterConfig::btcusdt();
    let idle = config
        .stream_idle_limit
        .expect("depth route has an idle bound");
    let worst = idle
        + RECEIVE_TURN
        + config.reconnect_backoff
        + config.transport_timeout * 3
        + DECISION_CADENCE;
    let watchdog = Duration::from_micros(NATIVE_WATCHDOG_US);
    assert!(
        worst < watchdog,
        "worst single recovery {worst:?} does not fit the {watchdog:?} watchdog"
    );
}
