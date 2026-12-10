use super::*;
use crate::{
    CalendarInference, CalendarSupport, LivePairedScore, calendar_paired_intervals,
    calendar_support, live_paired_intervals, score_terminal_return,
};
use sha2::{Digest, Sha256};
pub struct LiveProcedureReport {
    pub fixed: StudyReport,
    pub disposition: ResearchDisposition,
    pub reason: StudyReason,
    pub paired: [usize; 3],
    pub fixed_b1: StudyScoreSummary,
    pub adaptive: StudyScoreSummary,
    pub improvement: Option<StudyImprovementInterval>,
    pub coverage: Option<StudyCoverageInterval>,
    pub block_improvement: [Option<f64>; 3],
    pub digest: ArtifactDigest,
    pub assessed_at_us: UnixMicros,
    pub calendar_inference: Option<CalendarInference>,
    pub calendar_support: Option<[CalendarSupport; 3]>,
}
impl LiveProcedureStudy {
    pub(super) fn finish(&mut self, at: UnixMicros) -> Result<(), StudyError> {
        let fixed = self.study.take().ok_or(StudyError::NotReady)?.finish(at)?;
        let mut paired = [0; 3];
        let mut b1 = Vec::with_capacity(500);
        let mut adaptive = Vec::with_capacity(500);
        let mut blocks: [Vec<f64>; 3] = std::array::from_fn(|_| Vec::new());
        let mut pairs = Vec::with_capacity(500);
        let mut h = Sha256::new();
        h.update(self.protocol.policy_version());
        if self.protocol.policy_version() == CALENDAR_LIVE_STUDY_VERSION {
            h.update(CALENDAR_DEPENDENCE_VERSION);
            for n in CALENDAR_BANDWIDTHS {
                h.update((n as u64).to_le_bytes());
            }
            h.update(STUDY_BOOTSTRAP_SEED.to_le_bytes());
            h.update((STUDY_BOOTSTRAP_REPLICATES as u64).to_le_bytes());
        }
        h.update(LIVE_STUDY_RESOURCES.version());
        h.update(fixed.cohort_digest.0);
        for a in &self.audit {
            h.update(format!("{:?}", a));
        }
        for p in &self.origins {
            for x in [
                p.slot.number as u64,
                p.slot.scheduled_us,
                p.slot.actual_us,
                p.slot.deadline_us,
            ] {
                h.update(x.to_le_bytes());
            }
            for x in [p.record.map(|x| x as u64), p.issued_at_us] {
                h.update([u8::from(x.is_some())]);
                if let Some(x) = x {
                    h.update(x.to_le_bytes());
                }
            }
            h.update(format!("{:?}", p.model));
            h.update([u8::from(p.digest.is_some()), u8::from(p.forecast.is_some())]);
            if let Some(d) = p.digest {
                h.update(d.0);
            }
            if let Some(q) = p.forecast {
                for x in [q.center_bps, q.q10_bps, q.q50_bps, q.q90_bps] {
                    h.update(x.to_bits().to_le_bytes());
                }
            }
            h.update(format!("{:?}", p.reason));
            let Some(i) = p.record else {
                continue;
            };
            let r = &fixed.records()[i];
            let t = &fixed.timeline().rows()[r.timeline_index];
            let EvaluationLabelState::Matured(y) = t.state else {
                continue;
            };
            let Some(k) = p.slot.block else {
                continue;
            };
            if paired[k] >= STUDY_TEST_ROWS[k] || !r.eligible.iter().all(|x| *x) {
                continue;
            }
            let Some((reference, predicted)) = r.predictions[1].zip(p.forecast) else {
                continue;
            };
            let Ok(a) = score_terminal_return(y.return_bps, reference) else {
                continue;
            };
            let Ok(b) = score_terminal_return(y.return_bps, predicted) else {
                continue;
            };
            let delta = a.mean_pinball_bps - b.mean_pinball_bps;
            if !delta.is_finite() {
                continue;
            }
            b1.push(a);
            adaptive.push(b);
            paired[k] += 1;
            blocks[k].push(delta);
            pairs.push(LivePairedScore {
                scheduled_us: p.slot.scheduled_us,
                epochs: r
                    .provenance
                    .map(|s| s.map(|s| (s.route_sha256, s.generation))),
                block: k,
                improvement_bps: delta,
                covered: b.covered,
            });
        }
        let fixed_b1 = crate::statistical_study::live_score_summary(&b1);
        let adaptive = crate::statistical_study::live_score_summary(&adaptive);
        let block_improvement = blocks.map(|xs| {
            if xs.is_empty() {
                None
            } else {
                let mut mean = 0.;
                for x in &xs {
                    mean += x / xs.len() as f64;
                }
                Some(mean)
            }
        });
        let mut report = LiveProcedureReport {
            fixed,
            disposition: ResearchDisposition::Inconclusive,
            reason: StudyReason::InsufficientTest,
            paired,
            fixed_b1,
            adaptive,
            improvement: None,
            coverage: None,
            block_improvement,
            digest: ArtifactDigest(h.finalize().into()),
            assessed_at_us: at,
            calendar_inference: None,
            calendar_support: if self.protocol.policy_version() == CALENDAR_LIVE_STUDY_VERSION {
                calendar_support(&pairs, &self.protocol).ok()
            } else {
                None
            },
        };
        if report.fixed.counts.used_fit == 128
            && report.fixed.counts.used_calibration == 128
            && paired == STUDY_TEST_ROWS
        {
            let intervals = if self.protocol.policy_version() == CALENDAR_LIVE_STUDY_VERSION {
                calendar_paired_intervals(&pairs, &self.protocol).map(|value| {
                    value.map(|value| {
                        let intervals = (value.improvement, value.coverage);
                        report.calendar_inference = Some(value);
                        intervals
                    })
                })
            } else {
                live_paired_intervals(&pairs, self.protocol.origin_stride_us())
            };
            match intervals {
                Ok(Some((ci, cov))) => {
                    report.improvement = Some(ci);
                    report.coverage = Some(cov);
                    let checked = checked_gain(
                        report.fixed_b1.mean_pinball_bps,
                        report.adaptive.mean_pinball_bps,
                        report.adaptive.coverage,
                    );
                    let blocks = report
                        .block_improvement
                        .iter()
                        .flatten()
                        .filter(|x| **x > 0.)
                        .count();
                    report.disposition = if checked.is_some() {
                        ResearchDisposition::Rejected
                    } else {
                        ResearchDisposition::Inconclusive
                    };
                    let (gain, cover) = checked.unwrap_or((0., 0.));
                    report.reason = if checked.is_none() {
                        StudyReason::NumericalFailure
                    } else if report.fixed_b1.mean_pinball_bps == Some(0.) {
                        StudyReason::ZeroComparatorLoss
                    } else if !(0.75..=0.85).contains(&cover) {
                        StudyReason::PoorCoverage
                    } else if gain < 0.01 || ci.lower_bps <= 0. || blocks < 2 {
                        StudyReason::NoImprovement
                    } else {
                        report.disposition = ResearchDisposition::AcceptedForResearch;
                        StudyReason::Passed
                    };
                }
                Ok(None) => report.reason = StudyReason::UnsupportedDependence,
                Err(_) => report.reason = StudyReason::NumericalFailure,
            }
        }
        self.reason = InputReason::NotAdmitted;
        self.state = match report.disposition {
            ResearchDisposition::AcceptedForResearch => LiveStudyState::Accepted,
            ResearchDisposition::Rejected => LiveStudyState::Rejected,
            ResearchDisposition::Inconclusive => LiveStudyState::Inconclusive,
        };
        if self.state == LiveStudyState::Accepted {
            self.qualification = Some(Arc::new(ProcedureQualification::from_report(
                self.protocol.clone(),
                &report,
            )));
            self.reason = InputReason::None;
        }
        self.report = Some(report);
        Ok(())
    }
}
fn checked_gain(
    base: Option<f64>,
    value: Option<f64>,
    coverage: Option<f64>,
) -> Option<(f64, f64)> {
    let (base, value, coverage) = (base?, value?, coverage?);
    if !base.is_finite()
        || !value.is_finite()
        || !coverage.is_finite()
        || base < 0.
        || value < 0.
        || !(0. ..=1.).contains(&coverage)
    {
        return None;
    }
    let gain = if base == 0. {
        0.
    } else {
        (base - value) / base
    };
    gain.is_finite().then_some((gain, coverage))
}
#[cfg(test)]
mod numerical_tests {
    use super::*;
    #[test]
    fn live_primary_scores_never_admit_missing_or_overflowed_arithmetic() {
        assert!(checked_gain(None, Some(1.), Some(0.8)).is_none());
        assert!(checked_gain(Some(1.), Some(f64::NAN), Some(0.8)).is_none());
        assert!(checked_gain(Some(f64::MIN_POSITIVE), Some(f64::MAX), Some(0.8)).is_none());
        assert_eq!(
            checked_gain(Some(2.), Some(1.), Some(0.8)),
            Some((0.5, 0.8))
        );
    }
}
