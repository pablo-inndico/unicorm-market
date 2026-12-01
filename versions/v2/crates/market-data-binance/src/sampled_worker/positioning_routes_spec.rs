//! Pure population-selected perimeter; no resolver, socket, executor or worker.
use super::{AuthenticatedSampledRoute as Route, Credential, target_allowed, target_allowed_for};
use crate::positioning::{TOP_TRADER_ACCOUNT_ROUTE as F2, TOP_TRADER_POSITION_ROUTE as F3};
use reqwest::Url;
const CANARY: &str = "synthetic-positioning-route-canary";
fn url(origin: &str, path: &str) -> String {
    format!("{origin}{path}?symbol=BTCUSDT&period=5m&limit=1")
}
fn allows(text: &str, credential: &Credential, route: Route) -> bool {
    target_allowed_for(&Url::parse(text).unwrap(), credential, route)
}
#[test]
fn f3_production_route_is_authorized_only_for_the_position_endpoint() {
    let credential = Credential::new(CANARY, 7).unwrap();
    assert!(allows(
        &url("https://fapi.binance.com", F3),
        &credential,
        Route::Position
    ));
    assert!(!allows(
        &url("https://fapi.binance.com", F2),
        &credential,
        Route::Position
    ));
    assert!(!target_allowed(
        &Url::parse(&url("https://fapi.binance.com", F3)).unwrap(),
        &credential
    ));
}
#[test]
fn f3_test_route_requires_the_exact_socket_scoped_capability() {
    let address = "127.0.0.1:41234".parse().unwrap();
    let credential = Credential::for_loopback_test(CANARY, 7, address).unwrap();
    assert!(allows(
        &url("http://127.0.0.1:41234", F3),
        &credential,
        Route::Position
    ));
    for origin in [
        "http://127.0.0.1:41235",
        "http://127.0.0.2:41234",
        "https://fapi.binance.com",
    ] {
        assert!(!allows(&url(origin, F3), &credential, Route::Position));
    }
    assert!(!allows(
        &url("http://127.0.0.1:41234", F2),
        &credential,
        Route::Position
    ));
    assert!(!allows(
        &url("http://127.0.0.1:41234", F3),
        &Credential::new(CANARY, 7).unwrap(),
        Route::Position
    ));
}
#[test]
fn f2_default_keeps_its_original_population_and_destination_contract() {
    let production = Credential::new(CANARY, 7).unwrap();
    let fixture =
        Credential::for_loopback_test(CANARY, 7, "127.0.0.1:41234".parse().unwrap()).unwrap();
    for (origin, key) in [
        ("https://fapi.binance.com", &production),
        ("http://127.0.0.1:41234", &fixture),
    ] {
        assert!(target_allowed(&Url::parse(&url(origin, F2)).unwrap(), key));
        assert!(allows(&url(origin, F2), key, Route::Account));
        assert!(!target_allowed(&Url::parse(&url(origin, F3)).unwrap(), key));
        assert!(!allows(&url(origin, F3), key, Route::Account));
    }
    assert!(!allows(
        &url("http://127.0.0.1:41234", F2),
        &production,
        Route::Account
    ));
    assert!(!allows(
        &url("http://127.0.0.1:41235", F2),
        &fixture,
        Route::Account
    ));
}
#[test]
fn both_populations_retain_closed_origin_query_and_secret_checks() {
    let credential = Credential::new(CANARY, 7).unwrap();
    for (route, population) in [(F2, Route::Account), (F3, Route::Position)] {
        let base = url("https://fapi.binance.com", route);
        let invalid = [
            base.replace("https:", "http:"),
            base.replace("fapi.binance.com", "fapi.binance.com.evil"),
            base.replace("fapi.binance.com", "fapi.binance.com:444"),
            base.replace("fapi.binance.com", "user:pass@fapi.binance.com"),
            format!("{base}#fragment"),
            base.replace(route, &format!("{route}/")),
            base.replace(route, "/futures/data/globalLongShortAccountRatio"),
            base.replace(route, "/fapi/v1/fundingInfo"),
            base.replace("symbol=BTCUSDT", "symbol="),
            base.replace("period=5m", "period=1m"),
            base.replace("limit=1", "limit=2"),
            base.replace("&limit=1", ""),
            format!("{base}&symbol=ETHUSDT"),
            format!("{base}&period=5m"),
            format!("{base}&limit=1"),
            format!("{base}&extra=x"),
            format!("{base}&apiKey={CANARY}"),
            base.replace("BTCUSDT", CANARY),
        ];
        for value in invalid {
            assert!(!allows(&value, &credential, population));
        }
    }
}
