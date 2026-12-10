//! Reuse the frozen paired bootstrap; scheduled clocks are separate metadata.
use super::*;
#[derive(Clone, Copy, Debug)]
pub struct LivePairedScore {
    pub scheduled_us: UnixMicros,
    pub epochs: [Option<([u8; 32], u64)>; 3],
    pub block: usize,
    pub improvement_bps: v2_runtime_core::BasisPoints,
    pub covered: bool,
}
pub fn live_paired_intervals(
    pairs: &[LivePairedScore],
    stride: u64,
) -> Result<Option<(StudyImprovementInterval, StudyCoverageInterval)>, InputReason> {
    if pairs.len() > 642
        || stride == 0
        || pairs
            .iter()
            .any(|p| p.block > 2 || !p.improvement_bps.is_finite())
        || pairs.windows(2).any(|p| {
            p[1].block < p[0].block
                || p[1].block == p[0].block && p[1].scheduled_us <= p[0].scheduled_us
        })
    {
        return Err(InputReason::OutOfRange);
    }
    let native = pairs
        .iter()
        .map(|p| bootstrap::Pair {
            at: p.scheduled_us,
            epochs: p.epochs,
            block: p.block,
            improvement: p.improvement_bps,
            covered: p.covered,
        })
        .collect::<Vec<_>>();
    bootstrap::intervals(&native, stride)
}
/// Shared original positive-score means; no duplicate pinball or interval formula.
pub(crate) fn live_score_summary(scores: &[EvaluationScores]) -> StudyScoreSummary {
    reporting::scores::summary(scores.iter())
}
impl StatisticalStudy {
    pub(crate) fn validate_current_reference(
        &self,
        input: std::sync::Arc<AnalysisInputView>,
        c: &AnalysisReadContext,
    ) -> Result<(), StudyError> {
        self.timeline.validate_current_reference(input, c)?;
        Ok(())
    }
    pub(crate) fn timeline_suspend(&mut self, at: UnixMicros) -> Result<(), StudyError> {
        self.timeline.suspend_reference(at)?;
        Ok(())
    }
    pub(crate) fn timeline_reject(
        &mut self,
        reason: InputReason,
        at: UnixMicros,
    ) -> Result<(), StudyError> {
        self.timeline.reject_observation(reason, at)?;
        Ok(())
    }
}
