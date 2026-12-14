//! Observe each immutable sampled-price publication once; never renew its clocks.
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_runtime_core::ContextSnapshot;
#[derive(Default)]
pub(crate) struct ReferenceCursor {
    not_before: u64,
    last: Option<(Arc<ContextSnapshot>, Arc<SourceStamp>)>,
}
impl ReferenceCursor {
    pub(crate) fn suspend(&mut self, at: u64) {
        self.not_before = self.not_before.max(at);
    }
    pub(crate) fn is_new(
        &mut self,
        input: &AnalysisInputView,
        c: &AnalysisReadContext,
    ) -> Result<bool, InputReason> {
        if !Arc::ptr_eq(&input.settings, &c.settings) {
            return Err(InputReason::ForeignSettings);
        }
        let p = input.context.as_ref().ok_or(InputReason::Capacity)?;
        if !Arc::ptr_eq(&p.settings, &c.settings) {
            return Err(InputReason::ForeignSettings);
        }
        let stamp = p.source.as_ref().ok_or(InputReason::Capacity)?;
        if stamp.received_at_us <= self.not_before {
            return Ok(false);
        }
        if let Some((snapshot, old)) = &self.last {
            if **old == **stamp {
                return if Arc::ptr_eq(snapshot, &p.snapshot) {
                    Ok(false)
                } else {
                    Err(InputReason::MissingProvenance)
                };
            }
        }
        self.last = Some((p.snapshot.clone(), stamp.clone()));
        Ok(true)
    }
}
