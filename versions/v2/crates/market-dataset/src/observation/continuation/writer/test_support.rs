//! Opt-in Unix integration-fixture seam; ordinary builds do not expose it.
use super::CandidateWriter;
use std::fs::File;

impl CandidateWriter {
    /// Arm a fresh writer with one owned opaque payload for the next successful
    /// frame write. Refusal returns the exact payload to its caller. A caller
    /// controlling a blocking destructor must release it before writer teardown
    /// or disposal of any returned/caught payload. No callback is invoked here.
    #[doc(hidden)]
    pub fn interrupt_after_write_with_payload_for_test(
        &mut self,
        payload: Box<dyn std::any::Any + Send>,
    ) -> Result<(), Box<dyn std::any::Any + Send>> {
        if self.broken
            || self.ended
            || self.sequence != 1
            || self.next_state != 1
            || self.rows != 0
            || self.after_write_payload.is_some()
        {
            return Err(payload);
        }
        self.after_write_payload = Some(payload);
        Ok(())
    }

    /// Substitute an owned File ONLY on a fresh, successfully opened writer.
    ///
    /// This test-only opt-in capability preserves the original path/prefix,
    /// Settings, scope, counters and failure latch. Redirected writes do not
    /// make that original path a complete candidate. Return the original File
    /// for explicit disposal; refusal returns the replacement to its caller.
    #[doc(hidden)]
    pub fn substitute_fresh_file_for_test(&mut self, replacement: File) -> Result<File, File> {
        if self.broken || self.ended || self.sequence != 1 || self.next_state != 1 || self.rows != 0
        {
            return Err(replacement);
        }
        Ok(std::mem::replace(&mut self.data, replacement))
    }
}
#[cfg(test)]
#[path = "test_support_spec.rs"]
mod spec;
