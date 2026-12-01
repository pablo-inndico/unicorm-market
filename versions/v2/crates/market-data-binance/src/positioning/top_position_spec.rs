//! Pure F3 population/access/wire tests; no ambient credential or native resource.
use super::*;
use crate::{AdapterPairIdentity, FuturesMarketFamily};
use TopTraderPositionRatioError as E;
use TopTraderPositionRatioResponse as R;

fn request() -> TopTraderPositionRatioRequest {
    TopTraderPositionRatioRequest {
        market_family: FuturesMarketFamily::UsdM,
        symbol: AdapterPairIdentity::new("BTCUSDT").unwrap(),
        period_us: TOP_TRADER_POSITION_PERIOD_US,
        source_revision: 7,
        source_fingerprint: 81,
        sampler_generation: 3,
        request_sequence: 11,
        access: TopTraderPositionAccess::Ready {
            rotation_generation: 2,
        },
    }
}
fn body(ratio: &str, long: &str, short: &str) -> String {
    format!(
        r#"[{{"symbol":"BTCUSDT","longShortRatio":"{ratio}","longAccount":"{long}","shortAccount":"{short}","timestamp":600000}}]"#
    )
}
fn parse(body: &str) -> Result<R, E> {
    parse_top_trader_position_ratio_response(body, &request(), 600_000_010, 600_000_020)
}
#[test]
fn reported_f3_preserves_population_values_and_full_external_provenance() {
    let R::Reported(v) = parse(&body("4.0", "0.4", "0.6")).unwrap() else {
        panic!("reported F3 required")
    };
    assert_eq!(v.request, request());
    let mut zero_fingerprint = request();
    zero_fingerprint.source_fingerprint = 0;
    assert!(matches!(parse_top_trader_position_ratio_response(
        &body("4", "0.4", "0.6"), &zero_fingerprint, 600_000_010, 600_000_020,
    ), Ok(R::Reported(sample)) if sample.request.source_fingerprint == 0));
    assert_eq!(
        v.population(),
        TopTraderPositionPopulation::HighestMarginTwentyPercentPositions
    );
    assert_eq!(
        (
            v.long_short_ratio,
            v.long_position_fraction,
            v.short_position_fraction
        ),
        (4.0, 0.4, 0.6)
    );
    assert_eq!(
        (v.period_end_us, v.request_started_us, v.received_at_us),
        (600_000_000, 600_000_010, 600_000_020)
    );
    assert_eq!(
        TOP_TRADER_POSITION_ROUTE,
        "/futures/data/topLongShortPositionRatio"
    );
}
#[test]
fn empty_response_retains_identity_without_a_zero_fact() {
    assert_eq!(
        parse("[]"),
        Ok(R::NotReported {
            request: request(),
            request_started_us: 600_000_010,
            received_at_us: 600_000_020
        })
    );
}
#[test]
fn missing_access_refuses_a_provider_fact() {
    let mut r = request();
    r.access = TopTraderPositionAccess::Missing;
    assert_eq!(
        parse_top_trader_position_ratio_response(
            &body("2", "0.5", "0.5"),
            &r,
            600_000_010,
            600_000_020
        ),
        Err(E::MissingCredential)
    );
}
#[test]
fn rejected_access_is_distinct_from_missing_or_empty() {
    let mut r = request();
    r.access = TopTraderPositionAccess::Rejected;
    assert_eq!(
        parse_top_trader_position_ratio_response("[]", &r, 600_000_010, 600_000_020),
        Err(E::RejectedCredential)
    );
}
#[test]
fn zero_access_generation_is_not_ready_authority() {
    let mut r = request();
    r.access = TopTraderPositionAccess::Ready {
        rotation_generation: 0,
    };
    assert_eq!(
        parse_top_trader_position_ratio_response("[]", &r, 600_000_010, 600_000_020),
        Err(E::InvalidRequest)
    );
}
#[test]
fn invalid_request_identity_never_becomes_a_provider_sample() {
    let base = request();
    let candidates = [
        TopTraderPositionRatioRequest {
            market_family: FuturesMarketFamily::CoinM,
            ..base
        },
        TopTraderPositionRatioRequest {
            period_us: 1,
            ..base
        },
        TopTraderPositionRatioRequest {
            source_revision: 0,
            ..base
        },
        TopTraderPositionRatioRequest {
            sampler_generation: 0,
            ..base
        },
        TopTraderPositionRatioRequest {
            request_sequence: 0,
            ..base
        },
    ];
    for r in candidates {
        assert_eq!(
            parse_top_trader_position_ratio_response("[]", &r, 600_000_010, 600_000_020),
            Err(E::InvalidRequest)
        );
    }
}
#[test]
fn request_receive_clocks_remain_causal() {
    for (start, end) in [(0, 600_000_020), (600_000_021, 600_000_020)] {
        assert_eq!(
            parse_top_trader_position_ratio_response("[]", &request(), start, end),
            Err(E::InvalidClock)
        );
    }
}
#[test]
fn provider_period_cannot_be_future_zero_fractional_or_overflowed() {
    for value in ["0", "600001", "0.5", "18446744073709551615"] {
        let text = body("2", "0.5", "0.5").replace("600000", value);
        assert_eq!(parse(&text), Err(E::InvalidProviderTime));
    }
}
#[test]
fn mismatched_symbol_is_rejected() {
    assert_eq!(
        parse(&body("2", "0.5", "0.5").replace("BTCUSDT", "ETHUSDT")),
        Err(E::InvalidSymbol)
    );
}
#[test]
fn ratio_can_exceed_one_and_reported_zero_is_valid() {
    for ratio in ["0", "2.6166", "12345.0"] {
        let R::Reported(v) = parse(&body(ratio, "0.4", "0.5")).unwrap() else {
            panic!("reported value required")
        };
        assert_eq!(v.long_short_ratio, ratio.parse::<f64>().unwrap());
    }
}
#[test]
fn fractions_must_be_finite_bounded_and_nonnegative() {
    for value in ["-0.1", "1.1", "NaN", "inf", "-inf", "1e-999"] {
        assert_eq!(parse(&body("2", value, "0.5")), Err(E::InvalidValue));
        assert_eq!(parse(&body("2", "0.5", value)), Err(E::InvalidValue));
    }
}
#[test]
fn ratio_must_be_finite_nonnegative_and_not_decimal_underflow() {
    for ratio in ["-1", "NaN", "inf", "1e999", "1e-999"] {
        assert_eq!(parse(&body(ratio, "0.5", "0.5")), Err(E::InvalidValue));
    }
}
#[test]
fn positional_rows_and_extra_rows_are_not_latest_objects() {
    assert!(parse(r#"[["BTCUSDT","2","0.5","0.5",600000]]"#).is_err());
    let row = body("2", "0.5", "0.5");
    assert_eq!(
        parse(&format!(
            "[{},{}]",
            &row[1..row.len() - 1],
            &row[1..row.len() - 1]
        )),
        Err(E::InvalidShape)
    );
}
#[test]
fn duplicate_or_unknown_fields_never_silently_replace_identity() {
    for extra in [r#", "symbol":"ETHUSDT""#, r#", "period":"1m""#] {
        let text = body("2", "0.5", "0.5").replace("}]", &format!("{extra}}}]"));
        assert_eq!(parse(&text), Err(E::UnexpectedFields));
    }
}
#[test]
fn malformed_json_is_a_closed_error() {
    assert_eq!(parse("["), Err(E::InvalidJson));
}
#[test]
fn numeric_decimal_fields_are_not_accepted_as_provider_strings() {
    let text = body("2", "0.5", "0.5").replace(r#""longShortRatio":"2""#, r#""longShortRatio":2"#);
    assert_eq!(parse(&text), Err(E::InvalidValue));
}
#[test]
fn oversized_body_is_refused_before_json_allocation() {
    assert_eq!(
        parse(&" ".repeat(1024 * 1024 + 1)),
        Err(E::ResponseTooLarge)
    );
}
#[test]
fn provider_error_canary_never_enters_debug_or_display_diagnostics() {
    const CANARY: &str = "synthetic-f3-body-canary-not-a-key";
    let error = parse(&format!(r#"{{"code":-2015,"msg":"{CANARY}"}}"#)).unwrap_err();
    assert!(!format!("{error:?}/{error}").contains(CANARY));
    assert!(!format!("{:?}", request()).contains(CANARY));
}

#[test]
fn identical_clock_and_values_do_not_merge_account_and_position_populations() {
    use std::any::TypeId;
    let text = body("4", "0.4", "0.6");
    let R::Reported(position) = parse(&text).unwrap() else {
        panic!("F3 fact required")
    };
    let r = request();
    let account_request = TopTraderAccountRatioRequest {
        market_family: r.market_family,
        symbol: r.symbol,
        period_us: r.period_us,
        source_revision: r.source_revision,
        source_fingerprint: r.source_fingerprint,
        sampler_generation: r.sampler_generation,
        request_sequence: r.request_sequence,
        access: TopTraderAccountAccess::Ready {
            rotation_generation: 2,
        },
    };
    let TopTraderAccountRatioResponse::Reported(account) = parse_top_trader_account_ratio_response(
        &text,
        &account_request,
        position.request_started_us,
        position.received_at_us,
    )
    .unwrap() else {
        panic!("F2 fact required")
    };
    assert_eq!(position.period_end_us, account.period_end_us);
    assert_eq!(position.long_short_ratio, account.long_short_ratio);
    assert_eq!(
        position.long_position_fraction,
        account.long_account_fraction
    );
    assert_eq!(
        account.population(),
        TopTraderAccountPopulation::HighestMarginTwentyPercentAccounts
    );
    assert_eq!(
        position.population(),
        TopTraderPositionPopulation::HighestMarginTwentyPercentPositions
    );
    assert_ne!(TOP_TRADER_POSITION_ROUTE, TOP_TRADER_ACCOUNT_ROUTE);
    assert_ne!(
        TypeId::of::<TopTraderPositionRatioSample>(),
        TypeId::of::<TopTraderAccountRatioSample>()
    );
    assert_ne!(
        TypeId::of::<TopTraderPositionRatioSample>(),
        TypeId::of::<GlobalAccountRatioSample>()
    );
}
