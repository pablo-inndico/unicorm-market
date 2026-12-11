//! The adapters the status file reads, by route.
//!
//! An adapter is registered once when it is started, on the cold path;
//! the status writer reads its lock-free counters through the monitor.
//! A route whose adapter is started again shows the counters of the new
//! one and how many adapters it has had.
use std::sync::{Mutex, OnceLock};

use v2_market_data_binance::AdapterMonitor;

pub(crate) struct Route {
    pub(crate) name: &'static str,
    pub(crate) monitor: AdapterMonitor,
    /// Adapters started on this route, this one included.
    pub(crate) adapters: u64,
}

#[derive(Default)]
pub(crate) struct IntakeRegistry {
    routes: Mutex<Vec<Route>>,
}

impl IntakeRegistry {
    /// The adapter now serving `name`.
    pub(crate) fn register(&self, name: &'static str, monitor: AdapterMonitor) {
        let Ok(mut routes) = self.routes.lock() else {
            return;
        };
        match routes.iter_mut().find(|route| route.name == name) {
            Some(route) => {
                route.monitor = monitor;
                route.adapters += 1;
            }
            None => routes.push(Route {
                name,
                monitor,
                adapters: 1,
            }),
        }
    }

    /// Reads every route through `read`, in registration order.
    pub(crate) fn each<T>(&self, read: impl Fn(&Route) -> T) -> Vec<T> {
        self.routes
            .lock()
            .map_or_else(|_| Vec::new(), |routes| routes.iter().map(read).collect())
    }
}

/// The registry of the process.
pub(crate) fn intake() -> &'static IntakeRegistry {
    static INTAKE: OnceLock<IntakeRegistry> = OnceLock::new();
    INTAKE.get_or_init(IntakeRegistry::default)
}
