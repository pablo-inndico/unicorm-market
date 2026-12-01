use super::*;
use crate::observation::combined::outcome::error;

fn failure(stage: SemanticReplayStage, time: Option<u64>) -> SemanticDivergence {
    SemanticDivergence {
        stage,
        error: error("legacy/path", "unchanged reason"),
        location: time.map(|_| SemanticReplayLocation::RpiRecord { record_index: 4 }),
        causal_key: time.map(|t| (t, 0, 4, 1, 1, (0, 1))),
    }
}

#[test]
fn clean_only_means_no_reported_semantic_divergence() {
    assert_eq!(finish(vec![]).order, SemanticDivergenceOrder::Clean);
}

#[test]
fn earliest_located_failure_uses_frozen_clock_not_stage_or_diagnostic_text() {
    let entries = vec![
        failure(SemanticReplayStage::Reference, Some(90)),
        failure(SemanticReplayStage::RpiDepth, Some(10)),
    ];
    let result = finish(entries.clone());
    assert_eq!(
        result.divergences, entries,
        "retain original errors and stage results"
    );
    assert_eq!(
        result.order,
        SemanticDivergenceOrder::First {
            divergence_index: 1
        }
    );
}

#[test]
fn unlocated_failure_prevents_a_global_first_claim() {
    let result = finish(vec![
        failure(SemanticReplayStage::Reference, None),
        failure(SemanticReplayStage::RpiDepth, Some(10)),
    ]);
    assert_eq!(
        result.order,
        SemanticDivergenceOrder::Unordered {
            earliest_located_index: Some(1)
        }
    );
    assert_eq!(
        finish(vec![failure(SemanticReplayStage::Reference, None)]).order,
        SemanticDivergenceOrder::Unordered {
            earliest_located_index: None
        }
    );
}

#[test]
fn equal_clock_ties_use_stage_identity_not_insertion_order() {
    let a = failure(SemanticReplayStage::ExecutedTrade, Some(10));
    let b = failure(SemanticReplayStage::RpiDepth, Some(10));
    assert_eq!(
        finish(vec![a.clone(), b.clone()]).order,
        SemanticDivergenceOrder::First {
            divergence_index: 1
        }
    );
    assert_eq!(
        finish(vec![b, a]).order,
        SemanticDivergenceOrder::First {
            divergence_index: 0
        }
    );
}
