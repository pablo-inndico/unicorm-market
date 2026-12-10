#![allow(dead_code)]
#[path = "../estimator_common/mod.rs"]
mod models;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
pub struct Fixture {
    pub input: Arc<AnalysisInputView>,
    pub thesis: Arc<DescriptiveThesis>,
    pub opportunity: Arc<OpportunitySnapshot>,
    pub manifest: ModelManifest,
    pub vector: Arc<NativeFeatureVector>,
    pub context: AnalysisReadContext,
}
pub fn fixture() -> Fixture {
    let (a, request, vector) = models::fixture(BaselineModel::B1);
    let estimator = BaselineEstimator::new(prepare_baseline(a, &request).unwrap());
    let source = Arc::new(estimator.estimate(&vector, request.as_of_us).unwrap());
    let input = vector.selection.input.clone();
    let ep = input.evidence.as_ref().unwrap();
    let context = AnalysisReadContext {
        settings: request.settings,
        as_of_us: request.as_of_us,
        sources: vec![
            input
                .context
                .as_ref()
                .unwrap()
                .source
                .as_ref()
                .unwrap()
                .current
                .clone(),
            ep.executed.as_ref().unwrap().current.current.clone(),
            ep.liquidity.as_ref().unwrap().current.current.clone(),
        ],
        available_bytes: ANALYSIS_TOTAL_BYTES,
    };
    let thesis = Arc::new(describe_thesis(input.clone(), &context).unwrap());
    let manifest = estimator.manifest().clone();
    let opportunity = Arc::new(
        OpportunitySnapshot::from_analysis(
            Some(&source),
            ForecastHorizon::ElapsedTime {
                duration_us: manifest.identity.horizon_us,
            },
            Some(&manifest),
            Some(&vector),
            &context,
        )
        .unwrap(),
    );
    Fixture {
        input,
        thesis,
        opportunity,
        manifest,
        vector,
        context,
    }
}
pub fn explain(f: &Fixture) -> ExplanationSnapshot {
    explain_analysis(
        f.input.clone(),
        Some(&f.thesis),
        Some(&f.opportunity),
        Some(&f.manifest),
        Some(&f.vector),
        &f.context,
    )
    .unwrap()
}
