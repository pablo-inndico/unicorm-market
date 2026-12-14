use super::*;
impl Exporter {
    pub fn status(s: &LiveProcedureStudy, at: u64, source: u64, seq: u64, disk: usize) -> Value {
        let (rows, timeline, _) = parts(s);
        let mut mature = 0;
        let mut pending = 0;
        let mut excluded = 0;
        for t in timeline {
            match t.state {
                EvaluationLabelState::Pending => pending += 1,
                EvaluationLabelState::Matured(_) => mature += 1,
                _ => excluded += 1,
            }
        }
        let eligible = rows.iter().filter(|r| r.eligible[2]).count();
        let reasons: [usize; 6] = std::array::from_fn(|k| {
            rows.iter()
                .filter(|r| r.input_reasons[k] != InputReason::None)
                .count()
        });
        let last = rows
            .last()
            .map(|r| r.input_reasons.map(|x| format!("{x:?}")));
        json!({"schema":"live-procedure-study-v1","state":format!("{:?}",s.state()),"reason":format!("{:?}",s.reason()),
            "assessed_at_us":at,"end_us":s.protocol().timeline().test.end_us,
            "seal_due_us":s.protocol().timeline().calibration.end_us,
            "settings_revision":s.settings().revision(),"settings_fingerprint":s.settings().fingerprint(),
            "horizon_us":s.settings().candidate().operation_horizon_us,"observed":s.observed,"unavailable":s.unavailable,
            "recorded":rows.len(),"mature":mature,"pending":pending,"excluded":excluded,"c1_eligible":eligible,
            "missing_by_field":reasons,"last_input_reasons":last,"missed_slots":s.missed_slots(),
            "requested_bytes":s.requested_bytes().ok(),"disk_bytes":disk,"source_generation":source,"sequence":seq,
            "terminal":s.terminal(),"research_accepted":s.qualification().is_some(),"predictive_admission":false})
    }
    pub fn report(s: &LiveProcedureStudy, at: u64) -> Value {
        let Some(r) = s.report() else {
            return json!({"state":format!("{:?}",s.state()),"reason":format!("{:?}",s.reason()),
            "assessed_at_us":at,"disposition":"INCONCLUSIVE","admission":false});
        };
        json!({"state":format!("{:?}",s.state()),"disposition":format!("{:?}",r.disposition),"reason":format!("{:?}",r.reason),
            "digest":r.digest.hex(),"assessed_at_us":r.assessed_at_us,"paired":r.paired,
            "fixed_b1":summary(r.fixed_b1),"adaptive":summary(r.adaptive),
            "paired_improvement_ci_bps":r.improvement.map(|p|json!([p.lower_bps,p.upper_bps])),"coverage_ci_fraction":r.coverage.map(|p|json!([p.lower_fraction,p.upper_fraction])),
            "block_improvement_bps":r.block_improvement,"fixed_diagnostics":format!("{:?}",r.fixed.metrics),
            "secondary_disposition":format!("{:?}",r.fixed.disposition),"calendar":calendar::diagnostics(s,r),
            "research_accepted":s.qualification().is_some(),"predictive_admission":false})
    }
}

fn summary(s: StudyScoreSummary) -> Value {
    json!({"count":s.count,"mean_pinball_bps":s.mean_pinball_bps,"coverage_fraction":s.coverage,
        "mean_width_bps":s.mean_width_bps,"mean_interval_score_bps":s.mean_interval_score_bps})
}
