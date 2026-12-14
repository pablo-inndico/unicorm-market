use super::{
    spec::{envelope, ready, settings},
    *,
};
use crate::{
    RuntimeState, evidence_pipeline::EvidencePipeline, operator_projection::OperatorProjection,
    workers_market::accept_polled_futures_event,
};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use v2_market_observation::ObservationFamily;
use v2_runtime_core::{FileSettingsRepository, SessionRuntime, SettingsPort};

#[test]
fn actual_canonical_acceptance_forwards_one_rich_observation_and_rejection_forwards_none() {
    let input = settings();
    let port = SettingsPort::new();
    let mut candidate = input.candidate().clone();
    candidate.leverage = 2.0;
    let shared = port.apply(candidate.clone()).unwrap();
    let mut runtime = SessionRuntime::new(port.clone(), 8);
    runtime.apply_settings_snapshot(shared.clone());
    let state = Arc::new(Mutex::new(RuntimeState {
        settings: port,
        staged: candidate,
        repository: FileSettingsRepository::new(
            std::env::temp_dir().join("v2-liquidation-worker-settings"),
        ),
        runtime,
        status: "test".to_owned(),
        market_status: None,
        futures_market_status: None,
        spot_status: None,
        open_interest_status: None,
        market_enabled: true,
    }));
    let p = ObservationPipeline::new();
    ready(&p, &shared);
    let projection = OperatorProjection::start();
    let evidence = EvidencePipeline::start(8);
    let e = envelope(&input);
    accept_polled_futures_event(&state, &projection, &evidence, Some(e), &p);
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        if let Some(s) = p.snapshot() {
            let f = &s.families[usize::from(ObservationFamily::ForcedLiquidation.code() - 1)];
            if f.observed > 0 {
                assert_eq!(f.observed, 1);
                assert_eq!(f.generation, 3);
                assert_eq!(f.last_sequence, 0);
                assert_eq!(
                    f.telemetry.recoveries, 0,
                    "a duplicate legacy publication would add a generation recovery"
                );
                assert_eq!(
                    f.last_source.unwrap().settings_fingerprint,
                    shared.fingerprint()
                );
                break;
            }
        }
        assert!(
            Instant::now() < deadline,
            "rich observation was discarded after actual canonical acceptance"
        );
        std::thread::yield_now();
    }
    let before = state.lock().unwrap().runtime.canonical_revision();
    let mut bad = envelope(&input);
    if let MarketEvent::Liquidation(v) = &mut bad.event {
        v.source.instrument = "ETHUSDT".to_owned();
    }
    accept_polled_futures_event(&state, &projection, &evidence, Some(bad), &p);
    assert_eq!(
        state.lock().unwrap().runtime.canonical_revision(),
        before,
        "actual canonical rejection"
    );
    let s = p.snapshot().unwrap();
    assert_eq!(
        s.families[3].observed, 1,
        "canonical refusal cannot reach observation ingress"
    );
}

#[test]
fn real_port_keeps_raw_payload_zero_allocations_and_exact_full_disconnected_loss() {
    use super::super::ingress::ObservationIngress;
    let s = settings();
    let e = envelope(&s);
    let value = e.liquidation.unwrap();
    let (ingress, mut receiver) = ObservationIngress::bounded(s.clone());
    let (outcome, allocs) =
        crate::observation_pipeline_spec::count_local_handoff_allocations(|| {
            admit_to(&ingress, &e.event, value, &s)
        });
    assert_eq!(outcome, IngressOutcome::Accepted);
    assert_eq!(allocs, 0, "recording-OFF mapper plus actual admission");
    let item = receiver.try_next().unwrap();
    assert!(Arc::ptr_eq(&item.settings, &s));
    assert_eq!(item.observation, map(&e.event, value, &s).unwrap());
    let cap = ingress
        .snapshot()
        .family(ObservationFamily::ForcedLiquidation)
        .unwrap()
        .capacity;
    for _ in 0..cap {
        assert_eq!(
            admit_to(&ingress, &e.event, value, &s),
            IngressOutcome::Accepted
        );
    }
    assert_eq!(
        admit_to(&ingress, &e.event, value, &s),
        IngressOutcome::Full
    );
    assert_eq!(
        ingress
            .snapshot()
            .family(ObservationFamily::ForcedLiquidation)
            .unwrap()
            .drops,
        1
    );
    drop(receiver);
    assert_eq!(
        admit_to(&ingress, &e.event, value, &s),
        IngressOutcome::Disconnected
    );
    assert_eq!(
        ingress
            .snapshot()
            .family(ObservationFamily::ForcedLiquidation)
            .unwrap()
            .drops,
        2
    );
    let loss = ingress.take_losses();
    assert_eq!(loss.len(), 2);
    assert!(
        loss.iter()
            .all(|x| x.provider_sequence == 0 && x.source_generation == 3)
    );
    assert_eq!(
        ingress
            .snapshot()
            .family(ObservationFamily::ExecutedTrade)
            .unwrap()
            .drops,
        0
    );
}
#[test]
fn foreign_origin_cannot_advance_state_and_each_same_origin_refusal_counts_once() {
    use super::super::ingress::ObservationIngress;
    use v2_market_data_binance::liquidation::{LiquidationRejection, LiquidationRejectionBoundary};
    let s = settings();
    let e = envelope(&s);
    let Disposition::Available(v) = e.liquidation.unwrap() else {
        unreachable!()
    };
    let (ingress, _receiver) = ObservationIngress::bounded(s.clone());
    let mut foreign = v;
    foreign.market_family = v2_market_data_binance::FuturesMarketFamily::CoinM;
    foreign.source_generation = 999;
    let before = ingress.snapshot();
    assert_eq!(
        admit_to(&ingress, &e.event, Disposition::Available(foreign), &s),
        IngressOutcome::Unavailable
    );
    assert_eq!(ingress.snapshot(), before);
    let mut bad = v;
    bad.average_price = f64::NAN;
    assert_eq!(
        admit_to(&ingress, &e.event, Disposition::Available(bad), &s),
        IngressOutcome::Unavailable
    );
    let r = LiquidationRejectionBoundary {
        route: v2_market_data_binance::FuturesStreamRoute::Market,
        reason: LiquidationRejection::InvalidPrice,
        symbol: Some(v.symbol),
        pair: Some(v.pair),
        market_family: v.market_family,
        source_generation: v.source_generation,
        source_revision: 999,
        source_fingerprint: 999,
        event_time_us: v.event_time_us,
        receive_time_us: v.receive_time_us,
    };
    let mut r = Some(Disposition::Rejected(r));
    restamp(&mut r, &s);
    assert_eq!(
        admit_to(&ingress, &e.event, r.unwrap(), &s),
        IngressOutcome::Unavailable
    );
    assert_eq!(
        ingress
            .snapshot()
            .family(ObservationFamily::ForcedLiquidation)
            .unwrap()
            .drops,
        2
    );
    assert_eq!(ingress.take_losses().len(), 2);
}
