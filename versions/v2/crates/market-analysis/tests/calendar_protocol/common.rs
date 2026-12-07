use super::*;

/// Synthetic contract records only; the future-derived regressor is an oracle,
/// never real predictive evidence or an input to a market-data capture.
pub(super) fn rebuilt(
    f: &(Arc<AnalysisInputView>, AnalysisReadContext),
    at: u64,
    seq: u64,
    flow: f64,
    epoch: u64,
) -> (Arc<AnalysisInputView>, AnalysisReadContext) {
    let (mut input, mut c) = sampled(f, at, price(at), seq, flow);
    let evidence = Arc::make_mut(&mut input).evidence.as_mut().unwrap();
    for (owner, lineage) in [
        (InputOwner::ExecutedFlow, &mut evidence.executed),
        (InputOwner::Liquidity, &mut evidence.liquidity),
    ] {
        let lineage = lineage.as_mut().unwrap();
        let current = Arc::make_mut(&mut lineage.current);
        current.current.generation = epoch;
        current.window_generation = Some(epoch);
        if let Some(previous) = lineage.previous.as_mut() {
            let previous = Arc::make_mut(previous);
            previous.current.generation = epoch;
            if previous.window_generation.is_some() {
                previous.window_generation = Some(epoch);
            }
        }
        *c.sources.iter_mut().find(|s| s.owner == owner).unwrap() = current.current.clone();
    }
    (input, c)
}
