use super::*;
#[test]
fn unobserved_and_busy_transport_metadata_never_imply_socket_or_data_health() {
    let zero = MarketTransportSnapshot::from_coherent_epochs(Some([0, 0]));
    let busy = MarketTransportSnapshot::from_coherent_epochs(None);
    assert_eq!(zero.data_class, DataClass::QualityMetadata);
    assert_eq!(zero.usd_m.knowledge, TransportKnowledge::Unobserved);
    assert_eq!(busy.usd_m.knowledge, TransportKnowledge::ControlUnavailable);
    assert!(zero.usd_m.known_epoch.is_none() && busy.usd_m.known_epoch.is_none());
    let known = MarketTransportSnapshot::from_coherent_epochs(Some([8, 3]));
    assert_eq!(known.usd_m.known_epoch, Some(8));
    assert_eq!(known.coin_m.known_epoch, Some(3));
    assert_eq!(known.usd_m.knowledge, TransportKnowledge::Observed);
    assert_eq!(known.schema_version, 1);
}
