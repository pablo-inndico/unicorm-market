use super::*;
use crate::sampled_worker::transport::SampledFailureKind;
#[path = "auth_fixture.rs"]
mod fixture;
#[path = "auth_native_spec.rs"]
mod native;
#[path = "auth_worker_spec.rs"]
mod worker;
mod pure {
    use super::*;
    fn key() -> Credential {
        Credential::new("synthetic-f2-pure-canary", 3).unwrap()
    }
    #[test]
    fn target_accepts_only_the_complete_production_or_explicit_test_destination() {
        let url = reqwest::Url::parse("https://fapi.binance.com/futures/data/topLongShortAccountRatio?symbol=BTCUSDT&period=5m&limit=1").unwrap();
        assert!(
            target_allowed(&url, &key()),
            "valid exact F2 destination must be admitted"
        );
        let address = "127.0.0.1:12345".parse().unwrap();
        let test = Credential::for_loopback_test("synthetic-test-only", 1, address).unwrap();
        let local = reqwest::Url::parse("http://127.0.0.1:12345/futures/data/topLongShortAccountRatio?symbol=BTCUSDT&period=5m&limit=1").unwrap();
        assert!(target_allowed(&local, &test));
        assert!(
            !target_allowed(&url, &test),
            "test capability cannot send its canary to production"
        );
        assert!(
            !target_allowed(&local, &key()),
            "production key cannot use plain loopback HTTP"
        );
    }
    #[test]
    fn target_refuses_ambiguous_unsafe_or_wrong_population_requests() {
        let base = "https://fapi.binance.com/futures/data/topLongShortAccountRatio?symbol=BTCUSDT&period=5m&limit=1";
        for url in [
            base.replace("https:", "http:"),
            base.replace("fapi.binance.com", "example.com"),
            base.replace("fapi.binance.com", "fapi.binance.com:444"),
            base.replace("topLongShortAccountRatio", "globalLongShortAccountRatio"),
            base.replace("topLongShortAccountRatio", "topLongShortPositionRatio"),
            base.replace("BTCUSDT", "not-a-pair"),
            base.replace("period=5m", "period=1m"),
            base.replace("limit=1", "limit=2"),
            format!("{base}&symbol=ETHUSDT"),
            format!("{base}&apiKey=synthetic-query-canary"),
            format!("{base}#fragment"),
            base.replace("fapi.binance.com", "user:password@fapi.binance.com"),
        ] {
            assert!(!target_allowed(&reqwest::Url::parse(&url).unwrap(), &key()));
        }
    }
    #[test]
    fn response_debug_keeps_lengths_and_clocks_without_untrusted_body() {
        let body = br#"{"echo":"\u0073\u0065\u0063\u0072\u0065\u0074"}"#.to_vec();
        let response = SampledHttpResponse {
            body,
            request_started_us: 10,
            received_at_us: 20,
            source_revision: 7,
            source_fingerprint: 19,
            sampler_generation: 3,
            request_sequence: 1,
        };
        let debug = format!("{response:?}");
        assert!(
            !debug.contains("body: ["),
            "untrusted body bytes must never appear in Debug"
        );
        assert!(debug.contains("body_bytes") && debug.contains("request_started_us: 10"));
    }
    struct Public;
    impl SampledEndpoint for Public {
        type Request = ();
        type Output = ();
        fn request(&mut self, _: u64) -> Result<((), SampledHttpRequest), String> {
            Err("unused fixture".into())
        }
        fn parse(&mut self, _: (), _: SampledHttpResponse) -> Result<(), String> {
            Err("unused fixture".into())
        }
    }
    #[test]
    fn existing_public_endpoint_has_no_credential_or_new_rejection_behavior() {
        let mut value = Public;
        assert!(value.authorization().is_none());
        value.credential_rejected(&(), 3);
    }
}
