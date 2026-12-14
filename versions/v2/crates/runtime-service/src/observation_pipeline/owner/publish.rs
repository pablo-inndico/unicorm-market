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
    top_account: &crate::observation_pipeline::top_account_owner::TopAccountOwner,
    top_position: &crate::observation_pipeline::top_position_owner::TopPositionOwner,
) -> bool {
    let (global_account, global_account_change) = positioning
        .snapshot_pair(crate::now_us())
        .map_or((None, None), |(raw, change)| (Some(raw), Some(change)));
    let open_interest_view = open_interest.snapshot(recorder, recorder_state);
    publish_snapshot(
        cache,
        ingress,
        recorder,
        recorder_state,
        settings,
        ObservationSnapshotState {
            public_trades: Some(&rpi_trade.facts),
            reference_point_witness: Some(reference.point_witness()),
            oi_point_witness: Some(open_interest.point_witness()),
            reference_witness: Some(reference.trade_witness()),
            rpi_fact: rpi_trade.latest_fact(),
            top_position: super::super::top_position_status::from_owner(
                top_position,
                crate::now_us(),
            ),
            top_account: super::super::top_account_status::from_owner(top_account, crate::now_us()),
            families,
            metrics: rpi_trade.metrics(),
            reference: reference.snapshot(),
            open_interest: open_interest_view,
            liquidation: liquidation.snapshot(),
            global_account,
            global_account_change,
        },
    )
}
