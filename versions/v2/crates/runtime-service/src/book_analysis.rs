//! Single outer composition and dispatcher for the unified Roadmap6 channel.
mod attachment;
mod cache;
mod composition;
pub(crate) mod lane;
mod learning;
mod operator;
mod projection;
mod research;
use crate::RuntimeState;
use composition::CompositionLane;
use lane::{Capture, LaneCache};
pub(crate) use operator::respond;
use std::{
    sync::{Arc, Mutex, Weak},
    thread,
    time::Duration,
};
use v2_analysis_contracts::{BookInput, operator_book::*};
use v2_market_data_binance::ConnectionState;

pub(crate) fn start(
    state: Weak<Mutex<RuntimeState>>,
    reader: crate::analysis_provider::NativeReader,
) -> Arc<Mutex<LaneCache>> {
    let cache = Arc::new(Mutex::new(LaneCache::default()));
    let published = cache.clone();
    let models = Arc::new(v2_market_analysis::ModelRegistry::new());
    let mut lane = CompositionLane::new(published, reader.clone());
    lane.attach_models(models.clone());
    research::start(state.clone(), cache.clone(), reader.clone(), models.clone());
    learning::start(state.clone(), cache.clone(), reader.clone(), models);
    thread::Builder::new()
        .name("v2-analysis".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            while let Some(state) = state.upgrade() {
                if let Some(capture) = capture(&state) {
                    lane.tick(capture, crate::now_us(), || {
                        let state = state.try_lock().ok()?;
                        Some(cache::CurrentAuthority {
                            settings: state.runtime.applied_settings_snapshot()?.clone(),
                            source: state.runtime.market_source_state(),
                            fence: reader.stable_fence(),
                            enabled: state.market_enabled,
                            assessed_at_us: crate::now_us(),
                        })
                    });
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

pub(crate) mod reference;
