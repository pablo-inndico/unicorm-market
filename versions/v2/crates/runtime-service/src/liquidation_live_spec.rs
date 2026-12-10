//! Provider-value oracle and credential-free real-source campaign.
use super::*;
use crate::observation_pipeline::liquidation::port_validation::{
    Fixture, verify_provider as verify,
};
use v2_market_data_binance::liquidation::LiquidationStatus::{
    ExpiredInMatch, Filled, New, PartiallyFilled,
};
use v2_market_data_binance::liquidation::{
    LiquidationCompanionDisposition as Disposition, LiquidationRejection,
    LiquidationRejectionBoundary,
};
use v2_market_data_binance::{BinancePublicAdapter, ConnectionState, Subscription};

use v2_runtime_core::AggressorSide::{Buy, Sell};
use v2_runtime_core::MarketApplyOutcome;
#[test]
fn provider_oracle_varies_values_status_generation_provenance_and_quality_and_rejects_corruption() {
    for (index, (side, status, average, filled, missing)) in [
        (Buy, Filled, 12.5, 2.0_f64, false),
        (Sell, ExpiredInMatch, 3.25, 4.0, true),
        (Buy, New, 0.0, 0.0, false),
        (Sell, Filled, f64::MAX, 2.0, true),
        (Buy, PartiallyFilled, 7.75, 3.0, false),
        (Sell, Filled, 9.25, 2.0, true),
    ]
    .into_iter()
    .enumerate()
    {
        let mut f = Fixture::new();
        // An ordinary synthetic template; changed provider values are accepted
        // again before their sole public publication. Never used by live code.
        let mut input = f.prepare(side);
        let Some(Disposition::Available(mut value)) = input.liquidation else {
            unreachable!()
        };
        value.average_price = average;
        value.order_price = 51.0 + index as f64;
        value.original_quantity = filled.max(1.0) + 1.0;
        value.filled_quantity = filled;
        value.last_filled_quantity = filled;
        value.status = status;
        value.source_generation = 7 + index as u64 * 2;
        value.payload_identity_missing = missing;
        let MarketEvent::Liquidation(ref mut event) = input.event else {
            unreachable!()
        };
        event.price = value.order_price;
        event.original_quantity = value.original_quantity;
        event.filled_quantity = value.filled_quantity;
        input.liquidation = Some(Disposition::Available(value));
        assert_eq!(f.accept_provider(&input), MarketApplyOutcome::Accepted);
        if index >= 4 {
            let mut bad = input.clone();
            bad.liquidation = Some(Disposition::Rejected(LiquidationRejectionBoundary {
                route: v2_market_data_binance::FuturesStreamRoute::Market,
                reason: LiquidationRejection::InvalidPrice,
                symbol: Some(value.symbol),
                pair: Some(value.pair),
                market_family: value.market_family,
                source_generation: value.source_generation,
                source_revision: value.source_revision,
                source_fingerprint: value.source_fingerprint,
                event_time_us: value.event_time_us,
                receive_time_us: value.receive_time_us,
            }));
            assert_eq!(f.accept_provider(&bad), MarketApplyOutcome::Accepted);
            assert_eq!(f.send(&bad), IngressOutcome::Unavailable);
            if index == 5 {
                value.source_generation += 1;
                input.liquidation = Some(Disposition::Available(value));
            }
        }
        let expected = f.expected(&input);
        assert_eq!(f.send(&input), IngressOutcome::Accepted);
        let snapshot = f.drain(1, 0);
        verify(&snapshot, expected);
        if index >= 4 {
            assert_eq!(
                snapshot
                    .liquidation
                    .unwrap()
                    .window
                    .limitations
                    .contains(LimitationCode::AdmissionLoss),
                index == 4
            );
        }
        if index == 0 {
            let mut corrupt = (*snapshot).clone();
            corrupt
                .liquidation
                .as_mut()
                .unwrap()
                .latest
                .as_mut()
                .unwrap()
                .details
                .average_price += 1.0;
            let result = std::panic::catch_unwind(|| verify(&corrupt, expected));
            assert!(
                result.is_err(),
                "provider oracle accepted a corrupted latest price"
            );
            let mut contradictory = (*snapshot).clone();
            let window = &mut contradictory.liquidation.as_mut().unwrap().window;
            window.limitations.insert(LimitationCode::AdmissionLoss);
            for side in &mut window.sides {
                side.limitations.insert(LimitationCode::AdmissionLoss);
            }
            assert!(
                std::panic::catch_unwind(|| verify(&contradictory, expected)).is_err(),
                "provider oracle accepted numeric authority contradicted by AdmissionLoss"
            );
        }
        f.finish();
    }
}

#[test]
#[ignore = "credential-free Binance liquidation to actual async snapshot;70s observation in owned child"]
fn provider_liquidation_survives_canonical_public_port_and_async_publication() {
    diagnostic_unit_child(
        "observation_pipeline_spec::liquidation_live_spec::provider_liquidation_survives_canonical_public_port_and_async_publication",
        || {
            let mut f = Fixture::new();
            let mut config = AdapterConfig::btcusdt_market();
            config.symbol = f.settings.pair().as_str().into();
            config.pair = config.symbol.clone();
            config.source_revision = f.settings.revision();
            config.source_fingerprint = f.settings.fingerprint();
            config.reconnect_limit = f.settings.candidate().reconnect_limit;
            config.reconnect_backoff =
                Duration::from_micros(f.settings.candidate().recovery_backoff_us);
            config.subscriptions = vec![Subscription::Liquidations];
            println!(
                "LIQUIDATION_LIVE_CONFIG=endpoint={};bootstrap={};route={:?};symbol={};pair={};subscription={:?};observed_subscription_receipt=false;recording=false",
                config.endpoint,
                config.exchange_info_endpoint,
                config.route,
                config.symbol,
                config.pair,
                config.subscriptions
            );
            let mut adapter = BinancePublicAdapter::start(config).expect("TRANSPORT_START_FAILURE");
            let started = Instant::now();
            let deadline = started + Duration::from_secs(70);
            let (mut raw, mut refusals, mut valid) = (0_u64, 0_u64, 0_u64);
            while Instant::now() < deadline {
                if let Some(input) = adapter
                    .poll_with_companion()
                    .expect("TRANSPORT_POLL_FAILURE")
                {
                    raw += 1;
                    assert!(
                        matches!(input.event, MarketEvent::Liquidation(_)),
                        "UNEXPECTED_SOURCE_KIND"
                    );
                    assert_eq!(
                        f.accept_provider(&input),
                        MarketApplyOutcome::Accepted,
                        "CANONICAL_REJECTION"
                    );
                    match input.liquidation.expect("RICH_COMPANION_MISSING") {
                        Disposition::Rejected(boundary) => {
                            refusals += 1;
                            assert_eq!(
                                f.send(&input),
                                IngressOutcome::Unavailable,
                                "RICH_REFUSAL_NOT_ATTRIBUTED"
                            );
                            println!(
                                "LIQUIDATION_LIVE_RICH_REFUSAL=generation={};reason={:?};event_us={};receive_us={}",
                                boundary.source_generation,
                                boundary.reason,
                                boundary.event_time_us,
                                boundary.receive_time_us
                            );
                        }
                        Disposition::Available(_) => {
                            let expected = f.expected(&input);
                            assert_eq!(
                                f.send(&input),
                                IngressOutcome::Accepted,
                                "PUBLICATION_FAILURE"
                            );
                            let snapshot = f.drain(1, 0);
                            verify(&snapshot, expected);
                            println!(
                                "LIQUIDATION_LIVE_FACT=identity={:?};details={:?};window={:?};published_us={};publication_age_us={:?}",
                                expected.header.sample,
                                expected.payload,
                                snapshot.liquidation.unwrap().window,
                                snapshot.published_at_us,
                                snapshot
                                    .published_at_us
                                    .checked_sub(expected.header.sample.receive_time_us)
                            );
                            valid = 1;
                            break;
                        }
                    }
                } else {
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
            let status = adapter.status();
            adapter.stop();
            drop(adapter);
            let (drop_us, receipt_us) = f.finish();
            let outcome = if valid == 1 {
                "ENRICHED_SAMPLE"
            } else if refusals > 0 {
                "RICH_REFUSAL"
            } else if status.parse_errors > 0 {
                "PARSER_FAILURE"
            } else if status.recovery_attempts > 0 || status.state == ConnectionState::Unavailable {
                "TRANSPORT_OR_BOOTSTRAP_FAILURE"
            } else if status.source_generation == 0 || status.recovery_age_us > 0 {
                "BOOTSTRAP_OR_CONNECT_PENDING"
            } else {
                "NO_SAMPLES"
            };
            println!(
                "LIQUIDATION_LIVE_RESULT=outcome={outcome};raw={raw};rich_refusals={refusals};enriched={valid};elapsed_us={};adapter_latest_generation={};adapter_status={status:?};pipeline_drop_us={drop_us};owner_receipt_wait_us={receipt_us};adapter_native_join=false;adapter_containment=owned_child_exit",
                started.elapsed().as_micros(),
                status.source_generation
            );
            assert_eq!(status.drops, 0, "TRANSPORT_DROPS_PREVENT_CLEAN_LIVE_PROOF");
            assert_eq!(
                valid, 1,
                "live evidence inconclusive: {outcome}; silence is not zero liquidation activity; no automatic retry"
            );
        },
    );
}
