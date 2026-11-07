use super::*;
use crate::{AdapterPairIdentity, FuturesMarketFamily};
use serde_json::{Value, json};

const END_MS: u64 = 1_700_000_000_000;
const START_US: u64 = 1_700_000_000_001_000;
const RECEIVE_US: u64 = 1_700_000_000_002_000;

fn request() -> GlobalAccountRatioRequest {
    GlobalAccountRatioRequest {
        market_family: FuturesMarketFamily::UsdM,
        symbol: AdapterPairIdentity::new("BTCUSDT").unwrap(),
        period_us: GLOBAL_ACCOUNT_PERIOD_US,
        source_revision: 7,
        source_fingerprint: 19,
        sampler_generation: 3,
        request_sequence: 11,
    }
}

fn row() -> Value {
    json!({"symbol":"BTCUSDT","longShortRatio":"2.5000",
        "longAccount":"0.6000","shortAccount":"0.4000","timestamp":END_MS})
}

fn parse(row: Value) -> Result<GlobalAccountRatioResponse, GlobalAccountRatioError> {
    parse_global_account_ratio_response(&json!([row]).to_string(), &request(), START_US, RECEIVE_US)
}

#[test]
fn reported_values_and_all_request_metadata_survive_without_reconstruction() {
    let GlobalAccountRatioResponse::Reported(sample) = parse(row()).unwrap() else {
        panic!("provider row must remain reported");
    };
    assert_eq!(sample.request, request());
    assert_eq!(sample.long_short_ratio, 2.5);
    assert_ne!(
        sample.long_short_ratio,
        sample.long_account_fraction / sample.short_account_fraction
    );
    assert_eq!(
        (sample.long_account_fraction, sample.short_account_fraction),
        (0.6, 0.4)
    );
    assert_eq!(sample.period_end_us, 1_700_000_000_000_000);
    assert_eq!(
        (sample.request_started_us, sample.received_at_us),
        (START_US, RECEIVE_US)
    );
    assert_eq!(sample.request.period_us, 300_000_000);
}

#[test]
fn a_real_zero_and_an_old_valid_period_are_not_missing_or_malformed() {
    let mut value = row();
    value["longShortRatio"] = json!("0");
    value["longAccount"] = json!("0");
    value["shortAccount"] = json!("1");
    value["timestamp"] = json!(1_000_u64);
    let GlobalAccountRatioResponse::Reported(sample) = parse(value).unwrap() else {
        panic!("actual zero must not become missing");
    };
    assert_eq!(sample.long_short_ratio.to_bits(), 0.0_f64.to_bits());
    assert_eq!(sample.period_end_us, 1_000_000);
}

#[test]
fn empty_is_explicit_and_fingerprint_zero_is_not_a_reserved_missing_value() {
    assert_eq!(
        parse_global_account_ratio_response("[]", &request(), START_US, RECEIVE_US),
        Ok(GlobalAccountRatioResponse::NotReported {
            request: request(),
            request_started_us: START_US,
            received_at_us: RECEIVE_US,
        })
    );
    let mut identity = request();
    identity.source_fingerprint = 0;
    let GlobalAccountRatioResponse::Reported(sample) = parse_global_account_ratio_response(
        &json!([row()]).to_string(),
        &identity,
        START_US,
        RECEIVE_US,
    )
    .unwrap() else {
        panic!("valid fingerprint must be retained");
    };
    assert_eq!(sample.request, identity);
}

#[test]
fn malformed_shape_missing_fields_foreign_symbol_and_multiple_rows_are_refused() {
    for body in ["", "{", "{}", "null", "[null]", "[[]]", "[{}]"] {
        assert!(
            parse_global_account_ratio_response(body, &request(), START_US, RECEIVE_US).is_err()
        );
    }
    for field in [
        "symbol",
        "longShortRatio",
        "longAccount",
        "shortAccount",
        "timestamp",
    ] {
        let mut value = row();
        value.as_object_mut().unwrap().remove(field);
        assert!(parse(value).is_err(), "missing {field}");
    }
    let mut value = row();
    value["symbol"] = json!("ETHUSDT");
    assert_eq!(parse(value), Err(GlobalAccountRatioError::InvalidSymbol));
    assert!(
        parse_global_account_ratio_response(
            &json!([row(), row()]).to_string(),
            &request(),
            START_US,
            RECEIVE_US,
        )
        .is_err()
    );
}

#[test]
fn ratio_and_fraction_domains_reject_nonfinite_negative_and_underflow_values() {
    for scalar in ["NaN", "inf", "-1", "1e999", "1e-999", "-1e-999"] {
        let mut value = row();
        value["longShortRatio"] = json!(scalar);
        assert_eq!(
            parse(value),
            Err(GlobalAccountRatioError::InvalidValue),
            "ratio {scalar}"
        );
    }
    for field in ["longAccount", "shortAccount"] {
        for scalar in ["-0.01", "1.01", "NaN", "inf", "1e-999"] {
            let mut value = row();
            value[field] = json!(scalar);
            assert_eq!(
                parse(value),
                Err(GlobalAccountRatioError::InvalidValue),
                "{field} {scalar}"
            );
        }
    }
    for field in ["longShortRatio", "longAccount", "shortAccount"] {
        let mut value = row();
        value[field] = json!(0.5);
        assert_eq!(parse(value), Err(GlobalAccountRatioError::InvalidValue));
    }
}

#[test]
fn request_family_period_revision_generation_and_ordinal_are_not_inferred() {
    let body = json!([row()]).to_string();
    let base = request();
    let mut candidates = [base; 5];
    candidates[0].market_family = FuturesMarketFamily::CoinM;
    candidates[1].period_us = GLOBAL_ACCOUNT_PERIOD_US + 1;
    candidates[2].source_revision = 0;
    candidates[3].sampler_generation = 0;
    candidates[4].request_sequence = 0;
    for identity in candidates {
        assert_eq!(
            parse_global_account_ratio_response(&body, &identity, START_US, RECEIVE_US),
            Err(GlobalAccountRatioError::InvalidRequest)
        );
    }
}

#[test]
fn invalid_clock_future_provider_time_and_millisecond_overflow_are_refused() {
    for (start, receive) in [(0, RECEIVE_US), (START_US, 0), (RECEIVE_US, START_US)] {
        assert_eq!(
            parse_global_account_ratio_response("[]", &request(), start, receive),
            Err(GlobalAccountRatioError::InvalidClock)
        );
    }
    for stamp in [
        json!(0),
        json!(-1),
        json!("1000"),
        json!(18_446_744_073_709_552_u64),
        json!(RECEIVE_US / 1_000 + 1),
    ] {
        let mut value = row();
        value["timestamp"] = stamp;
        assert_eq!(
            parse(value),
            Err(GlobalAccountRatioError::InvalidProviderTime)
        );
    }
}

#[test]
fn unknown_schema_and_errors_cannot_echo_provider_data() {
    let canary = "synthetic-provider-error-canary";
    let mut value = row();
    value["unknown"] = json!(canary);
    let error = parse(value).unwrap_err();
    assert_eq!(error, GlobalAccountRatioError::UnexpectedFields);
    assert!(!format!("{error:?} {error}").contains(canary));
    assert_eq!(
        parse_global_account_ratio_response(canary, &request(), START_US, RECEIVE_US),
        Err(GlobalAccountRatioError::InvalidJson)
    );
}

#[test]
fn response_byte_cap_is_exact_and_independent_of_json_shape() {
    let cap = crate::sampled_worker::MAXIMUM_RESPONSE_BYTES;
    let at_cap = format!("[]{}", " ".repeat(cap - 2));
    assert!(matches!(
        parse_global_account_ratio_response(&at_cap, &request(), START_US, RECEIVE_US),
        Ok(GlobalAccountRatioResponse::NotReported { .. })
    ));
    assert_eq!(
        parse_global_account_ratio_response(&(at_cap + " "), &request(), START_US, RECEIVE_US),
        Err(GlobalAccountRatioError::ResponseTooLarge)
    );
}

fn literal_with_prefix(prefix: &str) -> String {
    format!(
        r#"[{{{prefix}"symbol":"BTCUSDT","longShortRatio":"2.5","longAccount":"0.6","shortAccount":"0.4","timestamp":1000}}]"#
    )
}

#[test]
fn duplicate_fields_cannot_hide_foreign_identity_invalid_values_or_times() {
    let cases = [
        ("symbol", r#""symbol":"ETHUSDT","#),
        ("ratio", r#""longShortRatio":"-1","#),
        ("timestamp", r#""timestamp":0,"#),
        ("escaped symbol", r#""sym\u0062ol":"ETHUSDT","#),
    ];
    let accepted = cases
        .into_iter()
        .filter_map(|(name, prefix)| {
            parse_global_account_ratio_response(
                &literal_with_prefix(prefix),
                &request(),
                START_US,
                RECEIVE_US,
            )
            .is_ok()
            .then_some(name)
        })
        .collect::<Vec<_>>();
    assert!(
        accepted.is_empty(),
        "duplicate fields were silently accepted: {accepted:?}"
    );
}

#[test]
fn one_escaped_key_keeps_the_same_valid_provider_symbol() {
    let body = literal_with_prefix("").replace(r#""symbol""#, r#""sym\u0062ol""#);
    assert!(matches!(
        parse_global_account_ratio_response(&body, &request(), START_US, RECEIVE_US),
        Ok(GlobalAccountRatioResponse::Reported(_))
    ));
}

#[test]
fn named_provider_fields_cannot_be_replaced_by_positional_values() {
    let body = r#"[["BTCUSDT","2.5","0.6","0.4",1000]]"#;
    assert!(
        parse_global_account_ratio_response(body, &request(), START_US, RECEIVE_US).is_err(),
        "a positional sequence is not a provider object with named fields"
    );
}
