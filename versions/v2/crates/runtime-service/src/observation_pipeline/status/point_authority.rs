//! Qualification only: metric formulas remain owned by the existing reducers.
use super::ObservationSnapshotState;
use crate::observation_pipeline::ingress::ObservationIngressSnapshot;
use v2_market_observation::{
    ObservationFamily, PointCurrencyQualitySnapshot, PointCurrencyState, PointInputQuality,
};
use v2_runtime_core::SharedSettingsSnapshot;

pub(super) struct PointQualification {
    pub quality: Box<PointCurrencyQualitySnapshot>,
    pub reference_current: bool,
    pub oi_relative: bool,
    pub oi_marked: bool,
    pub oi_quality_blocked: bool,
}
fn accounting_available(ingress: &ObservationIngressSnapshot, family: ObservationFamily) -> bool {
    ingress
        .family(family)
        .is_some_and(|r| r.lineage_overflow == 0)
}
pub(super) fn qualify(
    state: &ObservationSnapshotState<'_>,
    ingress: &ObservationIngressSnapshot,
    settings: &SharedSettingsSnapshot,
    published_at_us: u64,
) -> PointQualification {
    let mut q = PointQualification {
        quality: Box::default(),
        reference_current: false,
        oi_relative: false,
        oi_marked: false,
        oi_quality_blocked: false,
    };
    let read = ingress.point_currency.as_ref();
    if let (Some(witness), Some(snapshot)) =
        (state.reference_point_witness, state.reference.as_ref())
    {
        let (mut mark, mut index, current) = witness.qualify(snapshot, read, settings);
        causal(&mut mark, published_at_us);
        causal(&mut index, published_at_us);
        q.quality.mark = mark;
        q.quality.index = index;
        q.reference_current = current
            && mark.state == PointCurrencyState::Current
            && index.state == PointCurrencyState::Current
            && accounting_available(ingress, ObservationFamily::ReferencePrice);
    }
    if let (Some(witness), Some(snapshot)) = (state.oi_point_witness, state.open_interest.as_ref())
    {
        q.oi_quality_blocked = witness.quality_blocked();
        let (mut current, mut previous, relative, marked, mut mark) =
            witness.qualify(snapshot, read, settings);
        causal(&mut current, published_at_us);
        causal(&mut previous, published_at_us);
        causal(&mut mark, published_at_us);
        q.quality.oi_current = current;
        q.quality.oi_previous = previous;
        q.quality.oi_mark = mark;
        let accounting = accounting_available(ingress, ObservationFamily::CurrentOpenInterest);
        q.oi_relative = relative
            && accounting
            && current.state == PointCurrencyState::Current
            && previous.state == PointCurrencyState::Current;
        q.oi_marked = marked
            && current.state == PointCurrencyState::Current
            && mark.state == PointCurrencyState::Current
            && accounting
            && accounting_available(ingress, ObservationFamily::ReferencePrice);
    }
    if !q.reference_current
        && q.quality.mark.state == PointCurrencyState::Current
        && !accounting_available(ingress, ObservationFamily::ReferencePrice)
    {
        q.quality.mark.state = PointCurrencyState::ControlUnavailable;
    }
    q
}
fn causal(input: &mut PointInputQuality, cut: u64) {
    if input.state == PointCurrencyState::Current
        && input.input.is_some_and(|id| id.receive_time_us > cut)
    {
        input.state = PointCurrencyState::FutureReceiveTime;
    }
}

#[cfg(test)]
mod spec {
    use super::*;
    use v2_market_observation::{
        IdentityProvenance, MarketFamily, PairIdentity, ProviderSampleIdentity, SourceIdentity,
        SourceRoute, VenueId,
    };
    #[test]
    fn publication_cut_rejects_future_receive_time_without_rewriting_raw_identity_or_gap_state() {
        let source = SourceIdentity::new(
            VenueId::Binance,
            MarketFamily::UsdM,
            PairIdentity::new("BTCUSDT").unwrap(),
            SourceRoute::MarkPrice,
            IdentityProvenance::PayloadVerified,
            7,
            1,
            1,
        );
        let raw = ProviderSampleIdentity::new(source, 1, 100, 100).unwrap();
        let mut quality = PointInputQuality {
            input: Some(raw),
            state: PointCurrencyState::Current,
            ..Default::default()
        };
        causal(&mut quality, 99);
        assert_eq!(quality.state, PointCurrencyState::FutureReceiveTime);
        assert_eq!(quality.input, Some(raw));
        quality.state = PointCurrencyState::Current;
        causal(&mut quality, 100);
        assert_eq!(quality.state, PointCurrencyState::Current);
        quality.state = PointCurrencyState::AdmissionGap;
        causal(&mut quality, 99);
        assert_eq!(quality.state, PointCurrencyState::AdmissionGap);
    }
}
