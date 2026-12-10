//! Corrected-population suspension and conservative dependence feasibility.
use super::*;
impl LiveProcedureStudy {
    /// Erase pending endpoints before advancing; the original question stays frozen.
    pub fn suspend_reference(
        &mut self,
        at: UnixMicros,
        reason: InputReason,
    ) -> Result<(), StudyError> {
        if self.terminal() {
            return Err(StudyError::NotReady);
        }
        if !self.protocol.uses_sampled_context() {
            return Err(InputReason::WrongDefinition.into());
        }
        self.inner_mut().timeline_suspend(at)?;
        self.unavailable_input(at, reason)
    }
    /// True only when a later mature common pair permanently closes a short run.
    /// Every route/generation remains part of dependence identity, including raw sources.
    pub fn has_irreversible_dependence_gap(&self) -> bool {
        if self.protocol.policy_version() == CALENDAR_LIVE_STUDY_VERSION {
            // V3 retains all fragments and their real time gaps in calendar inference.
            return false;
        }
        let Some(study) = self.study.as_ref() else {
            return false;
        };
        let mut counts = [0; 3];
        let mut last = None;
        let mut run = 0;
        for p in &self.origins {
            let (Some(i), Some(block), Some(prediction)) = (p.record, p.slot.block, p.forecast)
            else {
                continue;
            };
            let r = &study.records()[i];
            let t = &study.timeline().rows()[r.timeline_index];
            let EvaluationLabelState::Matured(y) = t.state else {
                continue;
            };
            if counts[block] >= STUDY_TEST_ROWS[block] || !r.eligible.iter().all(|x| *x) {
                continue;
            }
            let Some(reference) = r.predictions[1] else {
                continue;
            };
            let (Ok(a), Ok(b)) = (
                crate::score_terminal_return(y.return_bps, reference),
                crate::score_terminal_return(y.return_bps, prediction),
            ) else {
                continue;
            };
            if !(a.mean_pinball_bps - b.mean_pinball_bps).is_finite() {
                continue;
            }
            counts[block] += 1;
            let epochs = r
                .provenance
                .map(|s| s.map(|s| (s.route_sha256, s.generation)));
            let point = (block, p.slot.scheduled_us, epochs);
            if closed_short_run(last, point, run, self.protocol.origin_stride_us()) {
                return true;
            }
            run = if last
                .is_some_and(|old| contiguous(old, point, self.protocol.origin_stride_us()))
            {
                run + 1
            } else {
                1
            };
            last = Some(point);
        }
        false
    }
}
type Point = (usize, u64, [Option<([u8; 32], u64)>; 3]);
fn contiguous(a: Point, b: Point, stride: u64) -> bool {
    a.0 == b.0 && b.1.checked_sub(a.1) == Some(stride) && a.2 == b.2
}
fn closed_short_run(last: Option<Point>, next: Point, run: usize, stride: u64) -> bool {
    last.is_some_and(|old| !contiguous(old, next, stride)) && run < STUDY_BLOCK_LENGTH
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sampled_stat_short_run_closes_on_each_source_epoch_slot_gap_or_block() {
        let a = (0, 100, [Some(([1; 32], 1)); 3]);
        for k in 0..3 {
            let mut b = (0, 110, a.2);
            b.2[k].as_mut().unwrap().1 = 2;
            assert!(closed_short_run(Some(a), b, 9, 10));
            assert!(!closed_short_run(Some(a), b, 10, 10));
        }
        assert!(closed_short_run(Some(a), (0, 120, a.2), 1, 10));
        assert!(closed_short_run(Some(a), (1, 110, a.2), 1, 10));
    }
    #[test]
    fn sampled_stat_open_or_continuing_short_run_never_stops_early() {
        let a = (0, 100, [Some(([1; 32], 1)); 3]);
        assert!(!closed_short_run(None, a, 0, 10));
        assert!(!closed_short_run(Some(a), (0, 110, a.2), 1, 10));
    }
}
