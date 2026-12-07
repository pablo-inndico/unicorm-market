use super::*;
impl Exporter {
    pub fn delta(
        &mut self,
        sink: &mut sink::StudySink,
        s: &LiveProcedureStudy,
    ) -> Result<(), String> {
        let (rows, timeline, models) = parts(s);
        for m in models {
            if !self.knows(m.digest()) {
                self.model(sink, m.artifact())?;
            }
        }
        for (i, r) in rows.iter().enumerate().skip(self.rows) {
            let t = &timeline[r.timeline_index];
            let provenance=r.provenance.map(|p|p.map(|p|json!({"route_sha256":ArtifactDigest(p.route_sha256).hex(),
                "generation":p.generation,"sequence":p.sequence,"publication_revision":p.publication_revision,
                "event_at_us":p.event_at_us,"received_at_us":p.received_at_us,
                "calculated_at_us":p.calculated_at_us,"published_at_us":p.published_at_us})));
            let value = json!({"type":"native_origin","index":i,"timeline_index":r.timeline_index,
                "origin_us":t.origin_us,"deadline_us":t.deadline_us,"phase":format!("{:?}",t.phase),
                "origin":endpoint(Some(t.origin)),"features":r.features,"eligible":r.eligible,
                "input_reasons":r.input_reasons.map(|v|format!("{v:?}")),"model_reasons":r.model_reasons.map(|v|format!("{v:?}")),
                "scopes":r.scopes.map(scope),"provenance":provenance,
                "predictions":r.predictions.map(terminal),"context_stratum":r.context_stratum});
            sink.append(
                "origins.jsonl",
                &serde_json::to_vec(&value).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            self.labels.push(0);
        }
        self.rows = rows.len();
        for (i, r) in rows.iter().enumerate() {
            let t = &timeline[r.timeline_index];
            let code = match t.state {
                EvaluationLabelState::Pending => 0,
                EvaluationLabelState::Matured(_) => 1,
                EvaluationLabelState::Excluded(_) => 2,
            };
            if self.labels[i] == code {
                continue;
            }
            let value = json!({"type":"terminal_label","index":i,"state":format!("{:?}",t.state),
                "endpoint":endpoint(t.endpoint),"return_bps":if let EvaluationLabelState::Matured(y)=t.state {Some(y.return_bps)}else{None}});
            sink.append(
                "labels.jsonl",
                &serde_json::to_vec(&value).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            self.labels[i] = code;
        }
        for a in s.slot_audit().iter().skip(self.audit) {
            let value = json!({"type":"slot_audit","number":a.number,"scheduled_us":a.scheduled_us,
                "attempted_at_us":a.attempted_at_us,"native_origin_us":a.native_origin_us,
                "record":a.record,"reason":format!("{:?}",a.reason)});
            sink.append(
                "origins.jsonl",
                &serde_json::to_vec(&value).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        }
        self.audit = s.slot_audit().len();
        for a in s.origins().iter().skip(self.origins) {
            let value = json!({"type":"procedure_forecast","slot":a.slot.number,"record":a.record,
                "scheduled_us":a.slot.scheduled_us,"origin_us":a.slot.actual_us,"deadline_us":a.slot.deadline_us,
                "issued_at_us":a.issued_at_us,"model":format!("{:?}",a.model),"digest":a.digest.map(|d|d.hex()),
                "forecast":terminal(a.forecast),"reason":format!("{:?}",a.reason)});
            sink.append(
                "origins.jsonl",
                &serde_json::to_vec(&value).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        }
        self.origins = s.origins().len();
        Ok(())
    }
}
