//! Opt-in TEST-ONLY joint collector; no market state, replay cursor or lock across work.
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;
use v2_runtime_core::SharedSettingsSnapshot;
#[path = "all_owner/contract_spec.rs"]
mod contract;
#[path = "all_owner/cpu_wall.rs"]
mod cpu_wall;
#[path = "all_owner/cpu_wall_hooks_spec.rs"]
mod cpu_wall_hooks;
#[path = "all_owner/distribution_spec.rs"]
mod distribution;
#[path = "all_owner/handoff_spec.rs"]
mod handoff_impl;
#[path = "all_owner/ordinary_spec.rs"]
mod ordinary;
#[path = "all_owner/report_spec.rs"]
mod report;
#[path = "all_owner/rpi_spec.rs"]
mod rpi;
#[path = "all_owner/state_spec.rs"]
mod state;
pub(crate) use handoff_impl::handoff;
pub(crate) use ordinary::{ordinary_begin, ordinary_complete, ordinary_end, ordinary_guard};
pub(crate) use report::{capture_unbound, finish};
pub(crate) use rpi::rpi_begin;
struct Recorder {
    settings: SharedSettingsSnapshot,
    ordinary: Mutex<state::Owner>,
    rpi: Mutex<state::Owner>,
    handoffs: state::Handoffs,
    epoch: OnceLock<Instant>,
    busy: AtomicU64,
}
static CONTEXT: OnceLock<Recorder> = OnceLock::new();
pub(crate) fn configure(settings: SharedSettingsSnapshot) -> bool {
    CONTEXT
        .set(Recorder {
            settings,
            ordinary: Mutex::new(state::Owner::new(false)),
            rpi: Mutex::new(state::Owner::new(true)),
            handoffs: state::Handoffs::new(),
            epoch: OnceLock::new(),
            busy: AtomicU64::new(0),
        })
        .is_ok()
}
pub(crate) fn arm(epoch: Instant) {
    CONTEXT.get().unwrap().epoch.set(epoch).unwrap();
}
fn matches(r: &Recorder, s: &SharedSettingsSnapshot) -> bool {
    Arc::ptr_eq(&r.settings, s)
}
fn owner<T>(r: &Recorder, rpi: bool, f: impl FnOnce(&mut state::Owner) -> T) -> Option<T> {
    match if rpi {
        r.rpi.try_lock()
    } else {
        r.ordinary.try_lock()
    } {
        Ok(mut s) => Some(f(&mut s)),
        Err(_) => {
            r.busy.fetch_add(1, Ordering::Relaxed);
            None
        }
    }
}
