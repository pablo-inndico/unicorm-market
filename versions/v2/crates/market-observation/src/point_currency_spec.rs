use super::*;
use crate::{
    IdentityProvenance, MarketFamily, ObservationSnapshot, PairIdentity, SourceIdentity,
    SourceRoute, VenueId,
};

#[test]
fn empty_currency_is_quality_metadata_with_no_implicit_input_authority() {
    let quality = PointCurrencyQualitySnapshot::default();
    assert_eq!(quality.schema_version, POINT_CURRENCY_SCHEMA_VERSION);
    assert_eq!(quality.schema_version, 3);
    assert_eq!(quality.data_class, DataClass::QualityMetadata);
    for input in [
        quality.mark,
        quality.index,
        quality.oi_current,
        quality.oi_previous,
        quality.oi_mark,
    ] {
        assert_eq!(input.state, PointCurrencyState::NoWitness);
        assert_eq!(input.producer, PointProducerKind::Unbound);
        assert_eq!(input.time_basis, PointTimeBasis::Unknown);
        assert!(input.input.is_none());
        assert!(input.known_epoch.is_none());
        assert!(input.admitted_epoch.is_none());
        assert!(input.applied_gap_revision.is_none());
        assert!(input.current_gap_revision.is_none());
        assert!(input.applied_scope_gap_revision.is_none());
        assert!(input.current_scope_gap_revision.is_none());
        assert!(input.gap_receive_time_us.is_none());
        assert!(input.unclocked_gap_detection_us.is_none());
    }
}

#[test]
fn currency_state_and_native_time_evidence_are_independent() {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::MarkPrice,
        IdentityProvenance::CompatibilityRoute,
        7,
        1,
        2,
    );
    let input = ProviderSampleIdentity::new(source, 10, 20, 21).unwrap();
    let mark = PointInputQuality {
        input: Some(input),
        producer: PointProducerKind::StreamingMark,
        state: PointCurrencyState::Current,
        known_epoch: Some(7),
        admitted_epoch: Some(7),
        applied_gap_revision: Some(0),
        current_gap_revision: Some(0),
        applied_scope_gap_revision: Some(0),
        current_scope_gap_revision: Some(0),
        gap_receive_time_us: None,
        unclocked_gap_detection_us: None,
        time_basis: PointTimeBasis::Unknown,
    };
    let quality = PointCurrencyQualitySnapshot {
        mark,
        ..Default::default()
    };
    assert_eq!(quality.mark.state, PointCurrencyState::Current);
    assert_eq!(quality.mark.time_basis, PointTimeBasis::Unknown);
    assert_eq!(quality.index.state, PointCurrencyState::NoWitness);
    assert_eq!(quality.oi_current.state, PointCurrencyState::NoWitness);
}

#[test]
fn quality_storage_is_fixed_and_absence_preserves_empty_snapshot_contract() {
    assert!(std::mem::size_of::<PointCurrencyQualitySnapshot>() <= 2_048);
    let snapshot = ObservationSnapshot::empty(1, 2, 30);
    assert!(snapshot.point_currency.is_none());
    assert!(snapshot.families.is_empty());
    assert!(snapshot.metrics.is_empty());
    assert!(snapshot.reference.is_none());
    assert!(snapshot.open_interest.is_none());
}
