use super::*;
use crate::observation_pipeline::mark_transport_spec::fixture::Fixture;

#[test]
fn actual_market_factory_reuses_its_clock_across_disable_and_replacement() {
    let f = Fixture::new();
    let mut worker = MarketWorker::new(f.pipeline.clone());
    let desired = crate::market_adapter_authority(&f.state.lock().unwrap()).unwrap();
    assert!(
        desired.futures_market_config.is_some(),
        "fixture needs an actual market route"
    );
    worker.active_authority = Some(desired.clone());
    worker.provenance = Some(SourceProvenanceAuthority::new(
        f.settings.revision(),
        f.settings.fingerprint(),
    ));
    let mut first = None;
    worker.ensure_market_adapter_with(&f.state, |config, _, owns_depth, _, clock, _| {
        assert_eq!(
            config.route,
            v2_market_data_binance::FuturesStreamRoute::Market
        );
        assert!(!owns_depth);
        let clock = clock.expect("market route silently creates a new clock on replacement");
        clock.observe(7);
        first = Some(clock);
        None
    });
    assert_eq!(
        worker.depth_generations.high_water(),
        0,
        "market must not share depth currency"
    );
    worker.depth_generations.observe(100);
    f.state.lock().unwrap().market_enabled = false;
    worker.disabled_turn(&f.state, &f.evidence);
    f.state.lock().unwrap().market_enabled = true;
    worker.active_authority = Some(desired);
    worker.provenance = Some(SourceProvenanceAuthority::new(
        f.settings.revision(),
        f.settings.fingerprint(),
    ));
    worker.ensure_market_adapter_with(&f.state, |_, _, _, _, clock, _| {
        let clock = clock.unwrap();
        assert_eq!(clock.high_water(), 7, "disable discarded market currency");
        clock.observe(8);
        None
    });
    assert_eq!(
        first.unwrap().high_water(),
        8,
        "replacement and retiring lifecycle must share the clock"
    );
    assert_eq!(worker.depth_generations.high_water(), 100);
}
