//! Compact native audit projection only. Never used as predictor input.
use super::*;
use serde_json::{Value, json};
use v2_market_analysis::{LiveProcedureStudy, ResearchStudyModel};
mod calendar;
mod delta;
mod status;
pub struct Exporter {
    rows: usize,
    audit: usize,
    origins: usize,
    labels: Vec<u8>,
    models: Vec<ArtifactDigest>,
}
pub(super) fn endpoint(p: Option<EvaluationReference>) -> Value {
    p.map_or(Value::Null, |p| {
        json!({"midpoint":p.midpoint,"generation":p.generation,"sequence":p.sequence,
        "publication_revision":p.publication_revision,"event_at_us":p.event_at_us,
        "received_at_us":p.received_at_us,"calculated_at_us":p.calculated_at_us,
        "published_at_us":p.published_at_us,"observed_at_us":p.observed_at_us})
    })
}

fn scope(s: Option<NativeMetricScope>) -> Value {
    let Some(NativeMetricScope {
        window_us,
        quality_window_us,
        region,
        previous_sequence,
        temporal_coverage_bps,
        sample_coverage_bps,
    }) = s
    else {
        return Value::Null;
    };
    let region = region.map(
        |BookRegion {
             bid_levels,
             ask_levels,
             farthest_bid,
             farthest_ask,
         }| json!([bid_levels, ask_levels, farthest_bid, farthest_ask]),
    );
    json!([
        window_us,
        quality_window_us,
        previous_sequence,
        temporal_coverage_bps,
        sample_coverage_bps,
        region
    ])
}
pub(super) fn native_quality(input: &AnalysisInputView) -> Value {
    let context = input.context.as_ref().map(|p| {
        json!({"fast_ready":p.snapshot.fast.ready,
        "slow_ready":p.snapshot.slow.ready,"slow_coverage_bps":p.snapshot.slow.coverage_bps,
        "window_generation":p.source.as_ref().and_then(|s|s.window_generation),
        "generation":p.source.as_ref().map(|s|s.current.generation)})
    });
    let evidence=input.evidence.as_ref().map(|p| {
        let quality=|f:&v2_runtime_core::EvidenceFamilySnapshot|json!({"source_limited":f.quality.source_limited,
            "warmup_complete":f.quality.warmup_complete,"temporal_coverage_bps":f.quality.temporal_coverage_bps,
            "sample_coverage_bps":f.quality.sample_coverage_bps,"observation_span_us":f.quality.observation_span_us,
            "loss_count":f.quality.loss_count,"limitation":f.limitation,
            "event_intensity":f.metrics.iter().find(|m|m.name=="event_intensity").and_then(|m|m.value)});
        json!({"flow":quality(&p.snapshot.executed_flow),"liquidity":quality(&p.snapshot.liquidity)})
    });
    json!({"context":context,"evidence":evidence})
}
fn terminal(p: Option<TerminalEstimate>) -> Value {
    p.map_or(Value::Null,|p|json!({"center_bps":p.center_bps,"q10_bps":p.q10_bps,"q50_bps":p.q50_bps,"q90_bps":p.q90_bps}))
}
fn parts(s: &LiveProcedureStudy) -> (&[StudyRecord], &[EvaluationRow], &[ResearchStudyModel]) {
    if let Some(r) = s.report() {
        (
            r.fixed.records(),
            r.fixed.timeline().rows(),
            r.fixed.models(),
        )
    } else {
        (
            s.inner().records(),
            s.inner().timeline().rows(),
            s.inner().models(),
        )
    }
}
impl Exporter {
    pub fn new() -> Self {
        Self {
            rows: 0,
            audit: 0,
            origins: 0,
            labels: Vec::with_capacity(4096),
            models: Vec::with_capacity(512),
        }
    }
    pub fn knows(&self, digest: ArtifactDigest) -> bool {
        self.models.contains(&digest)
    }
    pub fn model(
        &mut self,
        sink: &mut sink::StudySink,
        a: &BaselineArtifact,
    ) -> Result<(), String> {
        let (digest, _) =
            v2_market_analysis::baseline_artifact_identity(a).map_err(|e| format!("{e:?}"))?;
        if self.models.contains(&digest) {
            return Ok(());
        }
        if self.models.len() == 512 {
            return Err("MODEL_ARCHIVE_CAPACITY".into());
        }
        let bytes = v2_model_artifacts::encode_artifact(a).map_err(|e| format!("{e:?}"))?;
        let artifact = String::from_utf8(bytes).map_err(|_| "ARTIFACT_UTF8")?;
        let record = serde_json::to_vec(&json!({"digest":digest.hex(),"artifact":artifact}))
            .map_err(|e| e.to_string())?;
        sink.append("models.jsonl", &record)
            .map_err(|e| e.to_string())?;
        self.models.push(digest);
        Ok(())
    }
}

#[cfg(test)]
mod projection_spec;
