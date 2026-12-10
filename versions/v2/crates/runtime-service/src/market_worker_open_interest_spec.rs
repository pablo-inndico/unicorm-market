use std::time::Duration;

use v2_market_data_binance::{
    AdapterConfig, OpenInterestConfig, SourceProvenanceAuthority, SpotAdapterConfig,
};
use v2_runtime_core::BookDepth;

use crate::{
    MarketAdapterAuthority, market_adapter_control::adapter_requires_restart,
    market_worker::MarketWorker, observation_pipeline::ObservationPipeline,
};

fn authority() -> MarketAdapterAuthority {
    let mut public = AdapterConfig::btcusdt();
    public.source_revision = 1;
    public.source_fingerprint = 11;
    let mut market = AdapterConfig::btcusdt_market();
    market.source_revision = 1;
    market.source_fingerprint = 11;
    let mut spot = SpotAdapterConfig::btcusdt();
    spot.source_revision = 1;
    spot.source_fingerprint = 11;
    let mut interest = OpenInterestConfig::btcusdt();
    interest.endpoint = "http://127.0.0.1:9".to_owned();
    interest.cadence = Duration::from_secs(3_600);
    interest.source_revision = 1;
    interest.source_fingerprint = 11;
    MarketAdapterAuthority {
        futures_public_config: Some(public),
        futures_market_config: Some(market),
        spot_config: Some(spot),
        open_interest_config: Some(interest),
        book_view_depth: BookDepth::L5,
        source_revision: 1,
        source_fingerprint: 11,
    }
}

fn install_full_settings(worker: &mut MarketWorker, authority: &mut MarketAdapterAuthority) {
    use v2_runtime_core::{SettingsCandidate, SettingsPort};
    let Some(config) = authority.open_interest_config.as_ref() else {
        return;
    };
    if config.symbol.is_empty() {
        return;
    } // Preserve actual adapter-start failure oracle.
    let mut candidate = SettingsCandidate::minimal(&config.symbol);
    candidate.open_interest_poll_us = config.cadence.as_micros().try_into().unwrap();
    candidate.open_interest_freshness_us = candidate
        .open_interest_freshness_us
        .max(candidate.open_interest_poll_us);
    let settings = SettingsPort::new().apply(candidate).unwrap();
    authority.source_revision = settings.revision();
    authority.source_fingerprint = settings.fingerprint();
    for config in [
        authority.futures_public_config.as_mut(),
        authority.futures_market_config.as_mut(),
    ]
    .into_iter()
    .flatten()
    {
        config.source_revision = settings.revision();
        config.source_fingerprint = settings.fingerprint();
    }
    if let Some(config) = authority.spot_config.as_mut() {
        config.source_revision = settings.revision();
        config.source_fingerprint = settings.fingerprint();
    }
    if let Some(config) = authority.open_interest_config.as_mut() {
        config.source_revision = settings.revision();
        config.source_fingerprint = settings.fingerprint();
    }
    worker.provenance = Some(SourceProvenanceAuthority::new(
        settings.revision(),
        settings.fingerprint(),
    ));
    worker.applied_settings_snapshot = Some(settings);
}

fn recreate(worker: &mut MarketWorker, mut next: MarketAdapterAuthority, expected_generation: u64) {
    assert!(adapter_requires_restart(
        worker.active_authority.as_ref(),
        &next
    ));
    worker.interest_poller = None;
    install_full_settings(worker, &mut next);
    worker.active_authority = Some(next);
    worker.ensure_open_interest_adapter();
    assert!(worker.interest_poller.is_some());
    assert_eq!(
        worker
            .observation
            .current_open_interest_generation_for_test(),
        expected_generation
    );
}

#[test]
fn real_poller_recreation_advances_generation_for_every_declared_restart_cause() {
    let mut baseline = authority();
    let observation = ObservationPipeline::new();
    let mut worker = MarketWorker::new(observation);
    install_full_settings(&mut worker, &mut baseline);
    worker.active_authority = Some(baseline.clone());
    worker.ensure_open_interest_adapter();
    assert!(worker.interest_poller.is_some());
    assert_eq!(
        worker
            .observation
            .current_open_interest_generation_for_test(),
        1
    );

    let mut pair = baseline.clone();
    for config in [
        pair.futures_public_config.as_mut().unwrap(),
        pair.futures_market_config.as_mut().unwrap(),
    ] {
        config.symbol = "ETHUSDT".to_owned();
        config.pair = "ETHUSDT".to_owned();
    }
    pair.spot_config.as_mut().unwrap().symbol = "ETHUSDT".to_owned();
    pair.open_interest_config.as_mut().unwrap().symbol = "ETHUSDT".to_owned();
    recreate(&mut worker, pair.clone(), 2);

    let mut cadence = pair.clone();
    cadence.open_interest_config.as_mut().unwrap().cadence += Duration::from_secs(1);
    recreate(&mut worker, cadence.clone(), 3);

    let mut disabled = cadence.clone();
    disabled.open_interest_config = None;
    assert!(adapter_requires_restart(
        worker.active_authority.as_ref(),
        &disabled
    ));
    worker.interest_poller = None;
    worker.active_authority = Some(disabled.clone());
    worker.ensure_open_interest_adapter();
    assert!(worker.interest_poller.is_none());
    assert_eq!(
        worker
            .observation
            .current_open_interest_generation_for_test(),
        3
    );
    let mut enabled = disabled;
    enabled.open_interest_config = cadence.open_interest_config.clone();
    recreate(&mut worker, enabled.clone(), 4);

    let mut reconnect = enabled.clone();
    reconnect
        .futures_public_config
        .as_mut()
        .unwrap()
        .reconnect_limit += 1;
    recreate(&mut worker, reconnect.clone(), 5);

    let mut backoff = reconnect.clone();
    backoff
        .futures_market_config
        .as_mut()
        .unwrap()
        .reconnect_backoff += Duration::from_millis(1);
    recreate(&mut worker, backoff.clone(), 6);

    let mut sibling = backoff.clone();
    sibling.spot_config.as_mut().unwrap().channel_capacity += 1;
    recreate(&mut worker, sibling.clone(), 7);

    let mut invalid = sibling;
    invalid
        .open_interest_config
        .as_mut()
        .unwrap()
        .symbol
        .clear();
    assert!(adapter_requires_restart(
        worker.active_authority.as_ref(),
        &invalid
    ));
    worker.interest_poller = None;
    worker.active_authority = Some(invalid);
    worker.ensure_open_interest_adapter();
    assert!(worker.interest_poller.is_none());
    assert_eq!(
        worker
            .observation
            .current_open_interest_generation_for_test(),
        7,
        "failed construction must not advance the companion generation"
    );
}
