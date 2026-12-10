//! Map original adapter evidence once; select quality for the exact published input.
use super::{
    ingress::point_currency::{PointCurrencyRead, PointRole},
    point_transport::AppliedPoint,
};
use v2_market_data_binance::{
    MarkPriceCompanion,
    source_time::{SourceTimeBasis, SourceTimeEvidence},
};
use v2_market_observation::{
    PointCurrencyState, PointInputQuality, PointTimeBasis, ProviderSampleIdentity,
};
use v2_runtime_core::{MarketEvent, SharedSettingsSnapshot};
fn basis(value: SourceTimeBasis) -> PointTimeBasis {
    match value {
        SourceTimeBasis::Unknown => PointTimeBasis::Unknown,
        SourceTimeBasis::Provider => PointTimeBasis::Provider,
        SourceTimeBasis::ReceiveFallback => PointTimeBasis::ReceiveFallback,
    }
}
pub(super) fn mark(
    context: MarkPriceCompanion,
    time: Option<SourceTimeEvidence>,
) -> Option<PointTimeBasis> {
    time?.basis_for_mark(context).map(basis)
}
pub(super) fn oi(event: &MarketEvent, time: Option<SourceTimeEvidence>) -> Option<PointTimeBasis> {
    time.map_or(Some(PointTimeBasis::Unknown), |proof| {
        proof.basis_for_open_interest(event).map(basis)
    })
}
pub(super) fn selected(
    point: Option<&AppliedPoint>,
    input: Option<ProviderSampleIdentity>,
    role: PointRole,
    read: Option<&PointCurrencyRead>,
    settings: &SharedSettingsSnapshot,
) -> PointInputQuality {
    match (point, input) {
        (_, None) => PointInputQuality::default(),
        (None, Some(input)) => PointInputQuality {
            input: Some(input),
            ..Default::default()
        },
        (Some(point), Some(input)) if point.sample == input => point.quality(role, read, settings),
        _ => refused(input),
    }
}
pub(super) fn refused(input: Option<ProviderSampleIdentity>) -> PointInputQuality {
    PointInputQuality {
        input,
        state: PointCurrencyState::ContractMismatch,
        ..Default::default()
    }
}
