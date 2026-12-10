//! One opt-in native research consumer. Producers never wait for its work or I/O.
use super::cache::{CurrentAuthority, LaneCache};
use crate::{RuntimeState, analysis_provider::NativeReader};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, Weak},
    time::Duration,
};
use v2_analysis_contracts::*;
use v2_market_analysis::{LiveProcedureStudy, LiveStudyState, ModelRegistry};
mod export;
mod handoff;
mod outage_budget;
mod qualification;
#[cfg(test)]
mod recovery_budget_spec;
mod sampled_authority;
mod sampled_disposition;
mod sampled_driver;
mod sampled_worker;
mod sink;
mod transport_trail;
mod worker;

/// Publication contention is not evidence that the source was lost.
fn revokes_pending(reason: InputReason) -> bool {
    !matches!(
        reason,
        InputReason::Capacity | InputReason::OutOfOrder | InputReason::FutureInput
    )
}

#[cfg(test)]
mod loss_policy_tests {
    use super::*;
    #[test]
    fn live_capture_failure_policy_revokes_known_invalid_authority() {
        for r in [
            InputReason::Stale,
            InputReason::InvalidBook,
            InputReason::MissingInput,
            InputReason::GenerationChanged,
            InputReason::Discontinuous,
        ] {
            assert!(revokes_pending(r));
        }
        for r in [
            InputReason::Capacity,
            InputReason::OutOfOrder,
            InputReason::FutureInput,
        ] {
            assert!(!revokes_pending(r));
        }
    }
}
pub(super) fn start(
    state: Weak<Mutex<RuntimeState>>,
    cache: Arc<Mutex<LaneCache>>,
    reader: NativeReader,
    models: Arc<ModelRegistry>,
) {
    let qualification = std::env::var_os("V2_C1_QUALIFICATION_DIR").map(PathBuf::from);
    let is_qualification = qualification.is_some();
    let protocol = std::env::var("V2_LIVE_STUDY_PROTOCOL").ok();
    let Some(directory) =
        qualification.or_else(|| std::env::var_os("V2_LIVE_STUDY_DIR").map(PathBuf::from))
    else {
        return;
    };
    let start = std::env::var("V2_LIVE_STUDY_START_US")
        .ok()
        .and_then(|v| v.parse::<u64>().ok());
    std::thread::Builder::new()
        .name("v2-native-study".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if is_qualification {
                    qualification::run(state, cache, reader, directory.clone(), start)
                } else if matches!(
                    protocol.as_deref(),
                    Some(SAMPLED_LIVE_STUDY_VERSION | CALENDAR_LIVE_STUDY_VERSION)
                ) {
                    let selected = if protocol.as_deref() == Some(CALENDAR_LIVE_STUDY_VERSION) {
                        CALENDAR_LIVE_STUDY_VERSION
                    } else {
                        SAMPLED_LIVE_STUDY_VERSION
                    };
                    sampled_worker::run(
                        state,
                        cache,
                        reader,
                        models,
                        directory.clone(),
                        start,
                        selected,
                    )
                } else if protocol.as_deref().is_none_or(|p| p == LIVE_STUDY_VERSION) {
                    worker::run(state, cache, reader, models, directory.clone(), start)
                } else {
                    Err("UNSUPPORTED_STUDY_PROTOCOL".into())
                }
            }));
            if !matches!(result, Ok(Ok(()))) {
                // This actor owns only its trial. Canonical acquisition/learning continues.
                let message = match result {
                    Ok(Err(e)) => e,
                    _ => "STUDY_WORKER_FAULT".into(),
                };
                let _ = std::fs::write(
                    directory.join("worker-error.txt"),
                    message.as_bytes().get(..4096).unwrap_or(message.as_bytes()),
                );
            }
        })
        .expect("bounded native-study worker must start");
}
