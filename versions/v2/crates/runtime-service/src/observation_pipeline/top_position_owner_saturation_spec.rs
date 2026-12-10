//! Actual full F3 partition, preserving retry and peer fairness.
use super::*;
use v2_market_observation::{DataClass, SourceRoute};
#[test]
#[ignore = "owned native fixture; exact serial resource admission required"]
fn full_f3_partition_preserves_pending_and_processes_a_healthy_trade_peer() {
    use v2_market_observation::TradeSide;
    let mut f = Fixture::new();
    for _ in 0..32 {
        let item = f.prepare(4.0);
        f.admit(item).unwrap();
    }
    let pending = f.prepare(5.0);
    let original: TypedObservation = pending;
    let (outcome, pending) = f.admit(pending).unwrap_err();
    assert_eq!(outcome, IngressOutcome::Full);
    assert_eq!(pending.observation, original);
    assert!(Arc::ptr_eq(&pending.settings, &f.settings));
    let before = f.state().ingress.snapshot();
    let t = before
        .family(ObservationFamily::TopTraderPositionRatio)
        .unwrap();
    assert_eq!(
        (t.capacity, t.depth, t.high_water, t.drops),
        (32, 32, 32, 0)
    );
    assert!(t.authoritative);
    let mut peer = observation(&f.settings, false);
    peer.header.family = ObservationFamily::ExecutedTrade;
    peer.header.data_class = DataClass::DirectMarketEvent;
    peer.header.sample.source.route = SourceRoute::FuturesPublicTrade;
    peer.payload = ObservationPayload::ExecutedTrade {
        side: TradeSide::Buy,
        price: 100.0,
        total_quantity: 1.0,
    };
    let item = mapper::direct_work_item(peer, &f.settings).unwrap();
    assert_eq!(
        f.state().ingress.try_publish(item),
        IngressOutcome::Accepted
    );
    for _ in 0..6 {
        assert!(f.consume());
        if f.state().families[0].observed == 1 {
            break;
        }
    }
    assert_eq!(
        f.state().families[0].observed,
        1,
        "healthy peer must progress before F3 drains"
    );
    assert!(
        f.state()
            .ingress
            .snapshot()
            .family(ObservationFamily::TopTraderPositionRatio)
            .unwrap()
            .depth
            > 0
    );
    while f.consume() {}
    assert_eq!(f.publish().families[0].observed, 1);
    f.retry(pending).unwrap();
    let snapshot = f.process();
    f.verify(&snapshot, 35, 5.0);
    assert_eq!(snapshot.families[0].observed, 1);
    assert!(f.state().ingress.take_losses().is_empty());
    f.close();
    assert!(f.closed && f.owner.is_none() && f.history.is_none());
}
