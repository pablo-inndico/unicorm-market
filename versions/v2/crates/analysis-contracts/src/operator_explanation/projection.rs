use super::*;
pub(super) fn relation(value: ThesisRelation) -> &'static str {
    match value {
        ThesisRelation::Supporting => "SUPPORTING",
        ThesisRelation::Conflicting => "CONFLICTING",
        ThesisRelation::NonDirectional => "NON_DIRECTIONAL",
        ThesisRelation::Independent => "INDEPENDENT",
        ThesisRelation::Context => "CONTEXT",
        ThesisRelation::Unavailable => "UNAVAILABLE",
    }
}
fn state(value: AnalysisState) -> &'static str {
    match value {
        AnalysisState::Available => "AVAILABLE",
        AnalysisState::Advisory => "ADVISORY",
        AnalysisState::Disabled => "DISABLED",
        AnalysisState::Warming => "WARMING",
        AnalysisState::Stale => "STALE",
        AnalysisState::Unavailable => "UNAVAILABLE",
    }
}
fn agreement(value: ThesisAgreement) -> &'static str {
    match value {
        ThesisAgreement::BidHeavyWithBuys => "BID_HEAVY_WITH_BUYS",
        ThesisAgreement::AskHeavyWithSells => "ASK_HEAVY_WITH_SELLS",
        ThesisAgreement::Conflict => "CONFLICT",
        ThesisAgreement::NoJointDirection => "NO_JOINT_DIRECTION",
        ThesisAgreement::Unavailable => "UNAVAILABLE",
    }
}
/// Project an already runtime-qualified explanation. This does not qualify new inputs.
pub fn project_explanation(e: &ExplanationSnapshot) -> Result<ExplanationView, InputReason> {
    let model = e.model().map(|m| ExplanationModelView {
        kind: match m.kind {
            BaselineModel::B0 => "B0",
            BaselineModel::B1 => "B1",
            BaselineModel::C1 => "C1",
        }
        .into(),
        version: m.version.clone(),
        feature_version: m.features.version.clone(),
        instrument: m.instrument.clone(),
        venue: format!("{:?}", m.venue),
        market_type: format!("{:?}", m.market_type),
        horizon_us: m.horizon_us,
    });
    let estimate = e.opportunity.as_ref().and_then(|o| o.estimate());
    let view = ExplanationView {
        schema_version: e.schema_version,
        measurement_schema_version: v2_runtime_core::INTERNAL_MEASUREMENT_SCHEMA_VERSION,
        source_revision: e.settings.revision(),
        source_fingerprint: e.settings.fingerprint(),
        pair: e.settings.pair().as_str().into(),
        horizon_us: e.settings.candidate().operation_horizon_us,
        input_assessed_at_us: e.input.assessed_at_us,
        assessed_at_us: e.assessed_at_us,
        expires_at_us: e.expires_at_us,
        thesis_state: state(e.thesis_state).into(),
        thesis_reason: explanation_reason(e.thesis_reason).0.into(),
        thesis_code: e.thesis_code.into(),
        thesis_text: e.thesis_text.into(),
        agreement: e.agreement.map(|a| agreement(a).into()),
        opportunity_state: state(e.opportunity_state).into(),
        opportunity_reason: explanation_reason(e.opportunity_reason).0.into(),
        opportunity_code: e.opportunity_code.into(),
        opportunity_text: e.opportunity_text.into(),
        dominant_reason: explanation_reason(e.dominant_reason).0.into(),
        model,
        terminal_return_bits: estimate
            .map(|x| [x.center_bps, x.q10_bps, x.q50_bps, x.q90_bps].map(f64::to_bits)),
        origin_at_us: e.opportunity.as_ref().and_then(|o| o.origin_at_us()),
        outcome_at_us: e.opportunity.as_ref().and_then(|o| o.outcome_at_us()),
        opportunity_expires_at_us: e.opportunity.as_ref().and_then(|o| o.expires_at_us()),
        rows: std::array::from_fn(|k| {
            let row = e.rows[k];
            let contract = row.metric.contract();
            let native = e.reading(row.metric);
            ExplanationRowView {
                metric: row.metric as usize,
                namespace: match contract.namespace {
                    NativeNamespace::Context => "context",
                    NativeNamespace::LegacyEvidence => "legacy_evidence",
                }
                .into(),
                definition_version: contract.definition_version.into(),
                unit: contract.unit,
                relation: relation(row.relation).into(),
                reason: explanation_reason(row.reason).0.into(),
                code: row.code.into(),
                text: row.text.into(),
                model_input: row.model_input,
                value_bits: native
                    .filter(|_| row.reason == InputReason::None)
                    .and_then(|m| m.value)
                    .map(f64::to_bits),
                source: native
                    .and_then(|m| m.source.as_ref())
                    .map(|s| ExplanationSourceView {
                        owner: match s.current.owner {
                            InputOwner::Context => "CONTEXT",
                            InputOwner::ExecutedFlow => "EXECUTED_FLOW",
                            InputOwner::Liquidity => "LIQUIDITY",
                        }
                        .into(),
                        instrument: s.current.instrument.clone(),
                        route: s.current.route.clone(),
                        generation: s.current.generation,
                        sequence: s.current.sequence,
                        publication_revision: s.publication_revision,
                        event_at_us: s.event_at_us,
                        received_at_us: s.received_at_us,
                        calculated_at_us: s.calculated_at_us,
                        published_at_us: s.published_at_us,
                        window_generation: s.window_generation,
                    }),
                scope: native.and_then(|m| m.scope).map(|s| ExplanationScopeView {
                    window_us: s.window_us,
                    quality_window_us: s.quality_window_us,
                    previous_sequence: s.previous_sequence,
                    temporal_coverage_bps: s.temporal_coverage_bps,
                    sample_coverage_bps: s.sample_coverage_bps,
                    bid_levels: s.region.map(|r| r.bid_levels),
                    ask_levels: s.region.map(|r| r.ask_levels),
                    farthest_bid_bits: s.region.map(|r| r.farthest_bid.to_bits()),
                    farthest_ask_bits: s.region.map(|r| r.farthest_ask.to_bits()),
                }),
            }
        }),
    };
    super::codec::validate(&view)?;
    Ok(view)
}
