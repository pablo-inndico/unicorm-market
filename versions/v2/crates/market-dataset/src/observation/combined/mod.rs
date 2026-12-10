//! Offline linked-capture reconstruction. Never used by online market admission.
mod base_compatibility;
mod executed;
pub use base_compatibility::BaseReplayDisposition;
mod families;
mod input;
mod origins;
mod outcome;
pub use origins::{
    ReplayCausalKey, SemanticDivergence, SemanticDivergenceOrder, SemanticReplayDiagnostics,
    SemanticReplayLocation, SemanticReplayStage,
};
mod positioning;
mod publication;
pub use publication::{MarketPublicationContext, MarketPublicationReplay};
mod rpi;
pub use executed::ExecutedTradeReplay;

pub use outcome::{ReplayLimitation, SemanticOutcome};
pub use rpi::{ReplayTimelineEntry, ReplayTimelineOrigin};

use crate::observation::rpi_depth::{RpiDepthCapture, RpiDepthReplay};
use crate::observation::{
    BaseCaptureRunId, CausalReplayItem, GlobalAccountPublicationContext, ObservationFamilyCapture,
    ObservationReplayError, TopTraderAccountPublicationContext, TopTraderAccountPublicationReplay,
    TopTraderPositionPublicationContext, TopTraderPositionPublicationReplay,
};
use std::path::Path;
use v2_market_observation::positioning::{
    change_qualification::QualifiedGlobalAccountChangeSnapshot,
    top_account::change_qualification::QualifiedTopTraderAccountChangeSnapshot,
    top_position::change_qualification::QualifiedTopTraderPositionChangeSnapshot,
};
use v2_market_observation::{
    ObservationFamily, OpenInterestObservationSnapshot, ReferenceObservationSnapshot,
    liquidation::LiquidationWindowView,
};
use v2_runtime_core::SharedSettingsSnapshot;

/// Optional observed publication contexts retain their own assessment boundaries.
/// Their consistency is conditional evidence, not authentication of a recording.
#[derive(Clone, Debug, Default)]
pub struct SemanticReplayRequest {
    /// None means FullCapture. Some(MAX) still means explicit AsOf(MAX).
    pub assessed_at_us: Option<u64>,
    pub market_publication: Option<MarketPublicationContext>,
    pub global_account: Option<GlobalAccountPublicationContext>,
    pub top_account: Option<TopTraderAccountPublicationContext>,
    pub top_position: Option<TopTraderPositionPublicationContext>,
}

/// Raw inputs and losses stay separate from reconstructed or conditional results.
/// Diagnostics order only reported terminal failures with typed physical origins.
/// Any unlocated failure prevents a global-first claim; family outcomes stay intact.
#[derive(Clone, Debug)]
pub struct SemanticCaptureReplay {
    pub market_publication: MarketPublicationReplay,
    pub base_disposition: BaseReplayDisposition,
    pub settings: SharedSettingsSnapshot,
    pub base_capture_run_id: BaseCaptureRunId,
    pub assessed_at_us: u64,
    pub items: Vec<CausalReplayItem>,
    pub captures: Vec<(ObservationFamily, ObservationFamilyCapture)>,
    pub rpi_capture: RpiDepthCapture,
    pub timeline: Vec<ReplayTimelineEntry>,
    pub diagnostics: SemanticReplayDiagnostics,
    pub reference: SemanticOutcome<ReferenceObservationSnapshot>,
    pub open_interest: SemanticOutcome<OpenInterestObservationSnapshot>,
    pub liquidation: SemanticOutcome<LiquidationWindowView>,
    pub global_account: SemanticOutcome<QualifiedGlobalAccountChangeSnapshot>,
    pub top_account: SemanticOutcome<QualifiedTopTraderAccountChangeSnapshot>,
    pub top_position: SemanticOutcome<QualifiedTopTraderPositionChangeSnapshot>,
    pub global_account_publication: SemanticOutcome<QualifiedGlobalAccountChangeSnapshot>,
    pub top_account_publication: SemanticOutcome<TopTraderAccountPublicationReplay>,
    pub top_position_publication: SemanticOutcome<TopTraderPositionPublicationReplay>,
    pub rpi_depth: SemanticOutcome<RpiDepthReplay>,
    /// Legacy metrics remain raw; absent policy/prefix evidence cannot verify them.
    pub executed_trade: SemanticOutcome<ExecutedTradeReplay>,
}

/// Reconstruct supported companions using the same complete Settings Arc.
/// This is an explicit offline operation, not session recovery or online state.
/// Base integrity, linkage and future evidence fail closed before reconstruction;
/// one family's semantic refusal never installs saved totals or erases other results.
pub fn replay_capture(
    base_run: &Path,
    observation_root: &Path,
    settings: SharedSettingsSnapshot,
    request: SemanticReplayRequest,
) -> Result<SemanticCaptureReplay, ObservationReplayError> {
    let inputs = input::load(base_run, observation_root, &settings)?;
    let assessed_at_us = input::assess(&inputs, &request)?;
    let market_publication =
        publication::replay(&inputs, &settings, request.market_publication.as_ref());
    let reference = families::reference(&inputs, assessed_at_us, &settings);
    let open_interest = families::open_interest(
        &inputs,
        assessed_at_us,
        request.assessed_at_us.is_some(),
        &settings,
    );
    let liquidation = families::liquidation(&inputs, observation_root, &settings);
    let positioning = positioning::replay(&inputs, &settings, assessed_at_us, &request);
    let rpi_depth = rpi::reconstruct(&inputs.rpi_capture);
    let timeline = rpi::timeline(&inputs);
    let executed_trade =
        executed::reconstruct_located(inputs.capture(ObservationFamily::ExecutedTrade), &settings);
    let mut diagnostics = origins::DiagnosticsBuilder::new(&inputs);
    use SemanticReplayStage as S;
    diagnostics.report(S::Reference, &reference.outcome, reference.location);
    diagnostics.report(
        S::OpenInterest,
        &open_interest.outcome,
        open_interest.location,
    );
    diagnostics.report(S::Liquidation, &liquidation.outcome, liquidation.location);
    diagnostics.report(
        S::GlobalAccount,
        &positioning.global_account.outcome,
        positioning.global_account.location,
    );
    diagnostics.report(
        S::TopAccount,
        &positioning.top_account.outcome,
        positioning.top_account.location,
    );
    diagnostics.report(
        S::TopPosition,
        &positioning.top_position.outcome,
        positioning.top_position.location,
    );
    diagnostics.report(
        S::GlobalAccountPublication,
        &positioning.global_account_publication.outcome,
        positioning.global_account_publication.location,
    );
    diagnostics.report(
        S::TopAccountPublication,
        &positioning.top_account_publication.outcome,
        positioning.top_account_publication.location,
    );
    diagnostics.report(
        S::TopPositionPublication,
        &positioning.top_position_publication.outcome,
        positioning.top_position_publication.location,
    );
    diagnostics.report(
        S::RpiDepth,
        &rpi_depth.outcome,
        rpi_depth
            .record_index
            .map(|record_index| SemanticReplayLocation::RpiRecord { record_index }),
    );
    diagnostics.report(
        S::ExecutedTrade,
        &executed_trade.outcome,
        executed_trade
            .record_index
            .map(|record_index| SemanticReplayLocation::Observation {
                family: ObservationFamily::ExecutedTrade,
                record_index,
            }),
    );
    publication::report(&market_publication, &mut diagnostics);
    let diagnostics = diagnostics.finish();
    Ok(SemanticCaptureReplay {
        market_publication,
        base_disposition: inputs.base_disposition,
        settings,
        base_capture_run_id: inputs.id,
        assessed_at_us,
        items: inputs.items,
        captures: inputs.captures,
        rpi_capture: inputs.rpi_capture,
        timeline,
        diagnostics,
        reference: reference.outcome,
        open_interest: open_interest.outcome,
        liquidation: liquidation.outcome,
        rpi_depth: rpi_depth.outcome,
        executed_trade: executed_trade.outcome,
        global_account: positioning.global_account.outcome,
        top_account: positioning.top_account.outcome,
        top_position: positioning.top_position.outcome,
        global_account_publication: positioning.global_account_publication.outcome,
        top_account_publication: positioning.top_account_publication.outcome,
        top_position_publication: positioning.top_position_publication.outcome,
    })
}
