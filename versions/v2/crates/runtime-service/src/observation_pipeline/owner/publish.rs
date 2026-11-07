use v2_market_dataset::ObservationRecorderSet;
use v2_market_observation::FamilySnapshot;
use v2_runtime_core::SharedSettingsSnapshot;

use crate::observation_pipeline::{
    ingress::ObservationIngress,
    linked_recorder_supervisor::LinkedRecorderState,
    open_interest_owner::OpenInterestOwner,
    reference_owner::ReferenceOwner,
    rpi_trade::RpiTradeState,
    status::{ObservationCache, ObservationSnapshotState, publish_snapshot},
};

#[allow(clippy::too_many_arguments)]
pub(super) fn publish_owner_snapshot(
    cache: &ObservationCache,
    ingress: &ObservationIngress,
    recorder: Option<&ObservationRecorderSet>,
    recorder_state: LinkedRecorderState,
    settings: &SharedSettingsSnapshot,
    families: &[FamilySnapshot],
    rpi_trade: &RpiTradeState,
    reference: &ReferenceOwner,
    open_interest: &mut OpenInterestOwner,
    liquidation: &super::liquidation::LiquidationOwner,
    positioning: &crate::observation_pipeline::positioning_owner::PositioningOwner,
) -> bool {
    let (global_account, global_account_change) = positioning
        .snapshot_pair(crate::now_us())
        .map_or((None, None), |(raw, change)| (Some(raw), Some(change)));
    publish_snapshot(
        cache,
        ingress,
        recorder,
        recorder_state,
        settings,
        ObservationSnapshotState {
            families,
            metrics: rpi_trade.metrics(),
            reference: reference.snapshot(),
            open_interest: open_interest.snapshot(recorder, recorder_state),
            liquidation: liquidation.snapshot(),
            global_account,
            global_account_change,
        },
    )
}
