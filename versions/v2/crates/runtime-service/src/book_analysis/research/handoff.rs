//! Bounded ordinary-publication verification using the existing attachment guards.
use super::*;
use v2_runtime_core::SharedSettingsSnapshot;
fn current(state: &Weak<Mutex<RuntimeState>>, reader: &NativeReader) -> Option<CurrentAuthority> {
    let root = state.upgrade()?;
    let s = root.try_lock().ok()?;
    Some(CurrentAuthority {
        settings: s.runtime.applied_settings_snapshot()?.clone(),
        source: s.runtime.market_source_state(),
        fence: reader.stable_fence(),
        enabled: s.market_enabled,
        assessed_at_us: crate::now_us(),
    })
}
pub(super) fn verify(
    state: &Weak<Mutex<RuntimeState>>,
    cache: &Mutex<LaneCache>,
    reader: &NativeReader,
    models: &ModelRegistry,
    settings: &SharedSettingsSnapshot,
    proof: Arc<v2_market_analysis::ProcedureQualification>,
) -> Result<(), String> {
    let end = std::time::Instant::now() + Duration::from_secs(30);
    let mut admitted = false;
    while std::time::Instant::now() < end {
        if !admitted {
            match models.admit_procedure(proof.clone(), crate::now_us()) {
                Ok(_) => admitted = true,
                Err(InputReason::Capacity) => {}
                Err(e) => return Err(format!("HANDOFF_ADMISSION_{e:?}")),
            }
        }
        if let Some(a) = current(state, reader) {
            if !Arc::ptr_eq(&a.settings, settings) {
                return Err("HANDOFF_FOREIGN_SETTINGS".into());
            }
            // The ordinary surface rechecks completion freshness, Settings, source, fence
            // and model epoch. Its DTO is inspected only as a delivery receipt, never input.
            let view = super::super::attachment::capture(cache, &a, || current(state, reader));
            if admitted
                && view
                    .explanation
                    .is_some_and(|e| e.terminal_return_bits.is_some())
            {
                return Ok(());
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    Err("ACCEPTED_RESEARCH_BUT_FRESH_HANDOFF_UNAVAILABLE".into())
}
