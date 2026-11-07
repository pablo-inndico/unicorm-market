use v2_market_dataset::{ObservationRecorderLifecycle, ObservationRecorderSet};
use v2_market_observation::ObservationFamily;
use v2_runtime_core::SharedSettingsSnapshot;

const MAX_REASON_BYTES: usize = 2_048;

/// Bounded first cause plus count of failed operations, never the whole history.
#[derive(Default)]
pub(in crate::observation_pipeline) struct FailureSummary {
    count: u64,
    first: Option<String>,
}

impl FailureSummary {
    pub(in crate::observation_pipeline) fn record(&mut self, result: Result<(), String>) {
        if let Err(reason) = result {
            self.count = self.count.saturating_add(1);
            if self.first.is_none() {
                self.first = Some(bounded(&reason));
            }
        }
    }

    pub(in crate::observation_pipeline) fn finish(self) -> Result<(), String> {
        self.first.map_or(Ok(()), |first| {
            Err(bounded(&format!(
                "failure_events={}; first: {first}",
                self.count
            )))
        })
    }
}

fn bounded(reason: &str) -> String {
    let mut end = reason.len().min(MAX_REASON_BYTES);
    while !reason.is_char_boundary(end) {
        end -= 1;
    }
    // Copy the bounded prefix; truncating an owned large String would retain
    // its original unbounded backing allocation.
    reason[..end].to_owned()
}

pub(super) fn capture_health(
    recorder: &ObservationRecorderSet,
    settings: &SharedSettingsSnapshot,
) -> Result<(), String> {
    let capture = recorder.base_capture_run_id().clone();
    let mut failures = FailureSummary::default();
    for family in ObservationFamily::ALL {
        if !super::super::family_enabled(family, settings) {
            continue;
        }
        let status = recorder.status(family);
        if !status.complete
            && matches!(
                status.lifecycle,
                ObservationRecorderLifecycle::NeverStarted | ObservationRecorderLifecycle::Terminal
            )
        {
            failures.record(Err(format!(
                "capture {capture}, family {family:?}: incomplete {:?} writer",
                status.lifecycle
            )));
        }
    }
    failures.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_cause_and_saturating_count_are_retained_without_a_growing_list() {
        let mut failures = FailureSummary::default();
        failures.record(Err("capture-a".to_owned()));
        failures.count = u64::MAX;
        failures.record(Err("capture-b".to_owned()));
        assert_eq!(failures.count, u64::MAX);
        let reason = failures.finish().unwrap_err();
        assert!(reason.contains("capture-a"));
        assert!(!reason.contains("capture-b"));
    }

    #[test]
    fn retained_and_returned_reasons_have_bounded_utf8_storage() {
        let mut failures = FailureSummary::default();
        failures.record(Err("€".repeat(10_000)));
        let first = failures.first.as_ref().unwrap();
        assert!(first.len() <= MAX_REASON_BYTES);
        assert!(first.capacity() <= MAX_REASON_BYTES);
        let reason = failures.finish().unwrap_err();
        assert!(reason.len() <= MAX_REASON_BYTES);
        assert!(reason.capacity() <= MAX_REASON_BYTES);
        assert!(reason.is_char_boundary(reason.len()));
        assert!(FailureSummary::default().finish().is_ok());
    }
}
