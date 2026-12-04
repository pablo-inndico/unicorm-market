use super::*;
mod scores;
use scores::{ScoredOrigin, metrics};
pub struct StudyReport {
    protocol: Arc<FrozenStudyProtocol>,
    timeline: crate::ForwardEvaluator,
    records: Vec<StudyRecord>,
    models: Vec<ResearchStudyModel>,
    pub disposition: ResearchDisposition,
    pub reason: StudyReason,
    pub counts: StudyCounts,
    pub metrics: [Option<StudyModelMetrics>; 7],
    pub paired_improvement_ci: Option<StudyImprovementInterval>,
    pub coverage_ci: Option<StudyCoverageInterval>,
    pub relative_improvement: Option<v2_runtime_core::Ratio>,
    pub block_improvement_bps: [Option<v2_runtime_core::BasisPoints>; 3],
    pub ablation_delta_to_c1: [Option<v2_runtime_core::BasisPoints>; 4],
    pub cohort_digest: ArtifactDigest,
    pub assessed_at_us: UnixMicros,
    pub requested_bytes: usize,
}
impl StudyReport {
    pub fn settings(&self) -> &SharedSettingsSnapshot {
        self.protocol.settings()
    }
    pub fn protocol(&self) -> &Arc<FrozenStudyProtocol> {
        &self.protocol
    }
    pub fn models(&self) -> &[ResearchStudyModel] {
        &self.models
    }
    pub fn records(&self) -> &[StudyRecord] {
        &self.records
    }
    pub fn timeline(&self) -> &crate::ForwardEvaluator {
        &self.timeline
    }
}
impl StatisticalStudy {
    pub fn finish(mut self, at: UnixMicros) -> Result<StudyReport, StudyError> {
        if at < self.protocol.timeline().test.end_us {
            return Err(StudyError::NotReady);
        }
        self.advance(at)?;
        self.check_budget(0)?;
        let requested_bytes = self.requested_bytes()?;
        let mut counts = StudyCounts {
            recorded: self.records.len(),
            rejected_origins: self.rejected_origins,
            used_fit: self
                .eligible_indices(EvaluationPhase::Fit, STUDY_FIT_ROWS)
                .len(),
            used_calibration: self
                .eligible_indices(EvaluationPhase::Calibration, STUDY_CALIBRATION_ROWS)
                .len(),
            ..StudyCounts::default()
        };
        let mut scored = Vec::with_capacity(500);
        for (i, r) in self.records.iter().enumerate() {
            for (k, reason) in r.input_reasons.iter().enumerate() {
                counts.missing_inputs[k] += usize::from(*reason != InputReason::None);
            }
            counts.b1_eligible += usize::from(r.eligible[1]);
            counts.c1_eligible += usize::from(r.eligible[2]);
            let t = &self.timeline.rows()[r.timeline_index];
            match t.state {
                EvaluationLabelState::Pending => {
                    counts.pending_labels += 1;
                    continue;
                }
                EvaluationLabelState::Excluded(_) => {
                    counts.excluded_labels += 1;
                    continue;
                }
                _ => {}
            }
            if t.phase != EvaluationPhase::Test || !r.eligible.iter().all(|v| *v) {
                continue;
            }
            let block = self
                .protocol
                .test_blocks()
                .iter()
                .position(|b| t.origin_us >= b.start_us && t.origin_us < b.end_us)
                .ok_or(InputReason::WrongScope)?;
            if counts.per_test_block[block] >= STUDY_TEST_ROWS[block] {
                continue;
            }
            if r.predictions.iter().any(Option::is_none) {
                counts.missing_predictions += 1;
                continue;
            }
            let mut values = [None; 7];
            let mut failed = false;
            for (k, p) in r.predictions.iter().enumerate() {
                match crate::score_terminal_return(
                    self.label(i).ok_or(InputReason::MissingInput)?,
                    p.ok_or(InputReason::MissingInput)?,
                ) {
                    Ok(s) => values[k] = Some(s),
                    Err(_) => failed = true,
                }
            }
            if failed {
                counts.score_failures += 1;
                continue;
            }
            let mut scores = [values[0].ok_or(InputReason::NonFinite)?; 7];
            for (k, v) in values.into_iter().enumerate() {
                scores[k] = v.ok_or(InputReason::NonFinite)?;
            }
            scored.push(ScoredOrigin {
                record: i,
                block,
                stratum: r.context_stratum,
                scores,
            });
            counts.per_test_block[block] += 1;
        }
        counts.matched_test = scored.len();
        let metrics = std::array::from_fn(|k| metrics(&scored, k));
        let mut report = StudyReport {
            protocol: self.protocol.clone(),
            cohort_digest: model::row_digest(&self, &(0..self.records.len()).collect::<Vec<_>>()),
            disposition: ResearchDisposition::Inconclusive,
            reason: StudyReason::InsufficientTest,
            metrics,
            counts,
            paired_improvement_ci: None,
            coverage_ci: None,
            relative_improvement: None,
            block_improvement_bps: [None; 3],
            ablation_delta_to_c1: [None; 4],
            assessed_at_us: at,
            requested_bytes,
            timeline: self.timeline,
            records: self.records,
            models: self.models,
        };
        if let Some(reason) = self.seal_reason {
            report.reason = reason;
            return Ok(report);
        }
        if report.counts.used_fit < STUDY_FIT_ROWS {
            report.reason = StudyReason::InsufficientFit;
            return Ok(report);
        }
        if report.counts.used_calibration < STUDY_CALIBRATION_ROWS {
            report.reason = StudyReason::InsufficientCalibration;
            return Ok(report);
        }
        if report.metrics.iter().any(Option::is_none) {
            return Ok(report);
        }
        let b1 = report.metrics[1]
            .as_ref()
            .ok_or(InputReason::MissingInput)?;
        let c1 = report.metrics[2]
            .as_ref()
            .ok_or(InputReason::MissingInput)?;
        report.block_improvement_bps = std::array::from_fn(|k| {
            b1.blocks[k]
                .mean_pinball_bps
                .zip(c1.blocks[k].mean_pinball_bps)
                .map(|(b, c)| b - c)
        });
        report.ablation_delta_to_c1 = std::array::from_fn(|k| {
            report.metrics[k + 3]
                .as_ref()
                .map(|a| a.mean_pinball_bps - c1.mean_pinball_bps)
        });
        if report.counts.per_test_block != STUDY_TEST_ROWS {
            return Ok(report);
        }
        if b1.mean_pinball_bps == 0. {
            report.disposition = ResearchDisposition::Rejected;
            report.reason = StudyReason::ZeroComparatorLoss;
            return Ok(report);
        }
        let relative = (b1.mean_pinball_bps - c1.mean_pinball_bps) / b1.mean_pinball_bps;
        if !relative.is_finite() {
            report.reason = StudyReason::NumericalFailure;
            return Ok(report);
        }
        report.relative_improvement = Some(relative);
        let pairs: Vec<_> = scored
            .iter()
            .map(|s| {
                let r = &report.records[s.record];
                let t = &report.timeline.rows()[r.timeline_index];
                bootstrap::Pair {
                    at: t.origin_us,
                    epochs: r
                        .provenance
                        .map(|p| p.map(|p| (p.route_sha256, p.generation))),
                    block: s.block,
                    improvement: s.scores[1].mean_pinball_bps - s.scores[2].mean_pinball_bps,
                    covered: s.scores[2].covered,
                }
            })
            .collect();
        match bootstrap::intervals(&pairs, report.protocol.origin_stride_us()) {
            Ok(Some((ci, coverage))) => {
                report.paired_improvement_ci = Some(ci);
                report.coverage_ci = Some(coverage);
            }
            Ok(None) => {
                report.reason = StudyReason::UnsupportedDependence;
                return Ok(report);
            }
            Err(_) => {
                report.reason = StudyReason::NumericalFailure;
                return Ok(report);
            }
        }
        let positive = report
            .block_improvement_bps
            .iter()
            .flatten()
            .filter(|x| **x > 0.)
            .count();
        report.disposition = ResearchDisposition::Rejected;
        report.reason = if !(0.75..=0.85).contains(&c1.coverage) {
            StudyReason::PoorCoverage
        } else if relative < 0.01
            || positive < 2
            || report
                .paired_improvement_ci
                .is_none_or(|ci| ci.lower_bps <= 0.)
        {
            StudyReason::NoImprovement
        } else {
            report.disposition = ResearchDisposition::AcceptedForResearch;
            StudyReason::Passed
        };
        Ok(report)
    }
}
