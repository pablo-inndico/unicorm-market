use v2_market_observation::{
    RpiDepthGridProvenance, RpiDepthLossCause, RpiDepthLossLineage, RpiDepthObservation,
    SourceIdentity,
};
use v2_runtime_core::InstrumentGrid;

use super::rpi_depth_mapper::RpiDepthWorkItem;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct RpiDepthLossBoundary {
    pub(crate) lineage: RpiDepthLossLineage,
    pub(crate) identity: SourceIdentity,
    pub(crate) grid: InstrumentGrid,
    pub(crate) grid_provenance: RpiDepthGridProvenance,
}

pub(super) fn loss_from_item(
    item: &RpiDepthWorkItem,
    cause: RpiDepthLossCause,
) -> Option<RpiDepthLossBoundary> {
    let (identity, grid, provenance, ordinal, transport, admission, snapshot, tuple) =
        match &item.observation {
            RpiDepthObservation::Snapshot(value) => (
                value.identity,
                value.grid,
                value.grid_provenance?,
                value.apply_ordinal,
                value.transport_receive_time_us,
                value.admission_time_us,
                Some(value.last_update_id),
                None,
            ),
            RpiDepthObservation::Delta(value) => (
                value.identity,
                value.grid,
                value.grid_provenance?,
                value.apply_ordinal,
                value.transport_receive_time_us,
                value.admission_time_us,
                None,
                Some((
                    value.previous_final_update_id,
                    value.first_update_id,
                    value.final_update_id,
                )),
            ),
        };
    Some(RpiDepthLossBoundary {
        lineage: RpiDepthLossLineage {
            cause,
            expected_previous_u: None,
            observed_pu: tuple.map(|value| value.0),
            observed_first_u: tuple.map(|value| value.1),
            observed_final_u: tuple.map(|value| value.2),
            snapshot_update_id: snapshot,
            source_generation: identity.source_generation,
            apply_ordinal: ordinal,
            transport_receive_time_us: transport,
            admission_time_us: admission,
        },
        identity,
        grid,
        grid_provenance: provenance,
    })
}
