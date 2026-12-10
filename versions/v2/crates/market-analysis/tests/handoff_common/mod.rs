#![allow(dead_code)]
#![allow(
    clippy::duplicate_mod,
    reason = "reuse accepted private fixtures read-only without changing visibility"
)]
#[path = "../../../../fixtures/baseline-input.rs"]
mod inputs;
#[path = "../explanation_common/mod.rs"]
mod terminal;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
pub struct Fixture {
    pub request: Arc<AnalysisHandoffRequest>,
    pub context: AnalysisReadContext,
    pub manifest: Option<ModelManifest>,
    pub vector: Option<Arc<NativeFeatureVector>>,
}
pub fn missing_economics() -> Fixture {
    let (mut input, c) = inputs::fixture();
    Arc::make_mut(
        &mut Arc::make_mut(&mut input)
            .evidence
            .as_mut()
            .unwrap()
            .snapshot,
    )
    .executed_flow
    .metrics[0]
        .value = Some(0.5);
    let source = compose_unadmitted(input, &c).unwrap();
    let payoff = Arc::new(PayoffAuthoritySnapshot::assess(None, None, None, None, &c).unwrap());
    Fixture {
        request: Arc::new(AnalysisHandoffRequest {
            schema_version: 1,
            source,
            payoff,
        }),
        context: c,
        manifest: None,
        vector: None,
    }
}
pub fn positive_terminal() -> Fixture {
    let f = terminal::fixture();
    let explanation = Arc::new(terminal::explain(&f));
    let bytes = explanation.requested_bytes + std::mem::size_of::<AnalysisComposition>() + 16;
    let source = Arc::new(AnalysisComposition {
        settings: f.context.settings.clone(),
        input: f.input,
        thesis: f.thesis,
        opportunity: f.opportunity,
        explanation,
        assessed_at_us: f.context.as_of_us,
        requested_bytes: bytes,
        model: None,
    });
    let payoff = Arc::new(
        PayoffAuthoritySnapshot::assess(
            None,
            Some(&source.opportunity),
            Some(&f.manifest),
            Some(&f.vector),
            &f.context,
        )
        .unwrap(),
    );
    Fixture {
        request: Arc::new(AnalysisHandoffRequest {
            schema_version: 1,
            source,
            payoff,
        }),
        context: f.context,
        manifest: Some(f.manifest),
        vector: Some(f.vector),
    }
}
