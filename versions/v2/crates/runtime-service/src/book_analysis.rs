//! Single outer composition and dispatcher for the unified Roadmap6 channel.
pub(crate) mod lane;
mod operator;
mod projection;
use crate::RuntimeState;
use lane::{BookLane, Capture, LaneCache};
pub(crate) use operator::respond;
use std::{
    sync::{Arc, Mutex, Weak},
    thread,
    time::Duration,
};
use v2_analysis_contracts::{operator_book::*, BookInput};
use v2_market_data_binance::ConnectionState;

pub(crate) fn start(state: Weak<Mutex<RuntimeState>>) -> Arc<Mutex<LaneCache>> {
    let cache = Arc::new(Mutex::new(LaneCache::default()));
    let published = cache.clone();
    thread::Builder::new()
        .name("v2-analysis".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            let mut lane = BookLane::new(published);
            while let Some(state) = state.upgrade() {
                if let Some(capture) = capture(&state) {
                    lane.tick(capture, crate::now_us());
                }
                drop(state);
                thread::sleep(Duration::from_millis(25));
            }
        })
        .expect("analysis worker must start");
    cache
}
fn capture(state: &Mutex<RuntimeState>) -> Option<Capture> {
    let state = state.try_lock().ok()?;
    let settings = state.runtime.applied_settings_snapshot().cloned();
    let Some(s) = settings else {
        return Some(Capture::Disabled);
    };
    if !s.candidate().book_analysis.enabled {
        return Some(Capture::Disabled);
    }
    if !state.market_enabled {
        return Some(Capture::Unavailable(
            Some(s),
            "public capture is OFF; Ctrl+P in Settings".into(),
        ));
    }
    let source = state.runtime.market_source_state();
    let status = state.market_status.as_ref().filter(|a| {
        a.state == ConnectionState::Streaming
            && a.source_generation == source.source_generation
            && a.symbol == s.pair().as_str()
    });
    let Some(status) = status else {
        return Some(Capture::Unavailable(
            Some(s),
            "canonical source not streaming/aligned".into(),
        ));
    };
    Some(Capture::Input(BookInput {
        schema_version: 1,
        settings: s,
        market: Arc::new(state.runtime.market_snapshot()),
        route: status.source.clone(),
        revision: state.runtime.canonical_revision().max(1),
        published_at_us: crate::now_us(),
    }))
}
