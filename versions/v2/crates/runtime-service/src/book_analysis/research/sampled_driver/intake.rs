//! Fixed-size rejection accounting and one identity per invalid/absent episode.
use super::*;
#[derive(Default)]
pub(super) struct Intake {
    invalid: ReferenceCursor,
    missing: bool,
    pub authority_busy: u64,
    pub canonical_unsafe: u64,
    pub producer_revoking: u64,
    pub producer_loss_changed: u64,
    pub capture_busy: u64,
    pub capture_moved: u64,
    pub invalid_new: u64,
    pub invalid_cached: u64,
    pub missing_new: u64,
    pub missing_cached: u64,
    pub duplicate_or_pre_floor: u64,
    pub candidate_new: u64,
    pub accepted_new: u64,
    pub input_rejected: u64,
    /// Native reads excluded because a stamp was ahead of the reader's clock.
    pub future_input_excluded: u64,
    /// Native reads excluded because their Context generation differs.
    pub generation_changed_excluded: u64,
    pub last_fault: Option<&'static str>,
    pub last_floor_us: Option<u64>,
    pub candidate_received_us: Option<u64>,
    pub candidate_published_us: Option<u64>,
    pub last_blocker: Option<&'static str>,
}
impl Intake {
    pub fn candidate(&mut self, input: &AnalysisInputView) {
        let stamp = input.context.as_ref().and_then(|p| p.source.as_ref());
        self.candidate_received_us = stamp.map(|s| s.received_at_us);
        self.candidate_published_us = stamp.map(|s| s.published_at_us);
    }
    /// Only one invalidation for a repeated immutable publication/absence episode.
    pub fn invalid_once(
        &mut self,
        input: &AnalysisInputView,
        c: &AnalysisReadContext,
    ) -> Result<bool, InputReason> {
        if input.context.as_ref().is_none_or(|p| p.source.is_none()) {
            let first = !self.missing;
            self.missing = true;
            if first {
                self.missing_new += 1;
            } else {
                self.missing_cached += 1;
            }
            return Ok(first);
        }
        let first = self.invalid.is_new(input, c)?;
        if first {
            self.invalid_new += 1;
        } else {
            self.invalid_cached += 1;
        }
        Ok(first)
    }
    /// One future-stamped read is excluded; it never becomes a study observation.
    pub fn future_input(&mut self, site: &'static str) {
        self.future_input_excluded += 1;
        self.last_fault = Some(site);
        self.last_blocker = Some(site);
    }
    /// One generation-changed read is excluded; persistence ends via the watchdog.
    pub fn generation_changed(&mut self) {
        self.generation_changed_excluded += 1;
        self.last_fault = Some("STUDY_REFERENCE_GENERATION_CHANGED");
        self.last_blocker = self.last_fault;
    }
    /// An episode ends only after actual validated new-reference acceptance.
    pub fn accepted(&mut self) {
        self.invalid = Default::default();
        self.missing = false;
        self.accepted_new += 1;
        self.last_blocker = None;
    }
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({"schema":"native-reference-intake-v1",
            "authority_busy":self.authority_busy,"canonical_unsafe":self.canonical_unsafe,
            "producer_revoking":self.producer_revoking,"producer_loss_changed":self.producer_loss_changed,
            "capture_busy":self.capture_busy,"capture_moved":self.capture_moved,
            "invalid_publication_new":self.invalid_new,"invalid_publication_cached":self.invalid_cached,
            "missing_reference_new":self.missing_new,"missing_reference_cached":self.missing_cached,
            "duplicate_or_pre_floor":self.duplicate_or_pre_floor,"candidate_new":self.candidate_new,
            "accepted_new":self.accepted_new,"input_rejected":self.input_rejected,
            "last_receive_floor_us":self.last_floor_us,"candidate_received_at_us":self.candidate_received_us,
            "candidate_published_at_us":self.candidate_published_us,"last_blocker":self.last_blocker,
            "future_input_excluded":self.future_input_excluded,
            "generation_changed_excluded":self.generation_changed_excluded,"last_fault":self.last_fault})
    }
}
