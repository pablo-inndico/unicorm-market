use super::*;
fn row() -> String {
    let mut f: Vec<String> = [
        "tp1",
        "1",
        "2",
        "2",
        "600000030",
        "1",
        "2",
        "0",
        "BTCUSDT",
        "1",
        "4616189618054758400",
        "4600877379321698714",
        "4603579539098121011",
        "300000000",
        "600000000",
        "600000009",
        "600000010",
        "2",
        "30",
        "20",
        "5",
        "2",
        "2",
        "2",
        "3",
        "2",
        "1",
        "4613937818241073152",
        "8",
        "6",
        "ratio",
        "300000000",
        "0",
        "1",
        "1",
        "1",
        "0",
        "0",
    ]
    .iter()
    .map(|v| v.to_string())
    .collect();
    f.resize(56, "0".into());
    f[50] = "-".into();
    f.join(",")
}
#[test]
fn tp1_displays_provider_values_and_supplied_change_in_aligned_columns() {
    let v = parse(&row(), 2, 2, 600000031).expect("missing F3 row");
    let lines = lines(100, &v);
    let text = lines.iter().map(ToString::to_string).collect::<Vec<_>>();
    assert!(text.iter().any(|s| s.contains("Top trader positions")));
    assert!(text.iter().any(|s| s.contains("4.0000")));
    assert!(text.iter().any(|s| s.contains("3.0000")));
    let ratio = text
        .iter()
        .find(|s| s.contains("Long / short ratio"))
        .unwrap();
    let change = text
        .iter()
        .find(|s| s.contains("V2 relative change"))
        .unwrap();
    assert_eq!(ratio.rfind("ratio"), change.rfind("ratio"));
}
#[test]
fn tp1_missing_credential_is_explicit_and_never_a_zero_ratio() {
    let mut f = row().split(',').map(str::to_owned).collect::<Vec<_>>();
    f[6] = "5".into();
    f[9] = "0".into();
    for x in &mut f[10..18] {
        *x = "0".into();
    }
    f[18] = "-".into();
    f[19] = "-".into();
    f[21] = "25".into();
    f[22] = "0".into();
    f[23] = "0".into();
    f[25] = "5".into();
    f[26] = "0".into();
    f[27] = "0".into();
    let v = parse(&f.join(","), 2, 2, 600000031).unwrap();
    let text = lines(100, &v)
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("MissingCredential"));
    assert!(text.contains("UNAVAILABLE"));
    assert!(text.contains("--"));
}
#[test]
fn tp1_rejects_foreign_identity_unknown_version_and_hidden_values() {
    for index in [1usize, 2, 3, 28] {
        let mut f = row().split(',').map(str::to_owned).collect::<Vec<_>>();
        f[index] = "999".into();
        assert!(parse(&f.join(","), 2, 2, 600000031).is_err());
    }
    let mut f = row().split(',').map(str::to_owned).collect::<Vec<_>>();
    f[26] = "0".into();
    assert!(parse(&f.join(","), 2, 2, 600000031).is_err());
}
#[test]
fn tp1_origin_keeps_its_own_settings_instead_of_current_identity() {
    let mut f = row().split(',').map(str::to_owned).collect::<Vec<_>>();
    f[6] = "5".into();
    f[25] = "5".into();
    f[26] = "0".into();
    f[27] = "0".into();
    f[36] = "1".into();
    f[37] = "1".into();
    let origin = [
        "26",
        "1",
        "600000020",
        "1",
        "4",
        "9",
        "0",
        "600000020",
        "600000020",
        "0",
        "1",
        "1",
        "BTCUSDT",
        "8",
        "1",
        "1",
        "1",
        "88",
    ];
    for (i, x) in origin.iter().enumerate() {
        f[38 + i] = x.to_string();
    }
    f[49] = v2_market_observation::MarketFamily::UsdM.code().to_string();
    f[51] = v2_market_observation::SourceRoute::TopTraderPositionRatio
        .code()
        .to_string();
    f[47] = v2_market_observation::LimitationSet::from_codes([
        v2_market_observation::LimitationCode::CredentialUnavailable,
        v2_market_observation::LimitationCode::SourceUnavailable,
    ])
    .iter()
    .fold(0u64, |b, c| b | (1u64 << (c.code() - 1)))
    .to_string();
    let v = parse(&f.join(","), 2, 2, 600000031).unwrap();
    let text = lines(100, &v)
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("AccessRejected"));
    assert!(text.contains("1 / 88"));
    assert!(text.contains("observed"));
}

#[test]
fn tp1_refuses_authority_when_observed_ingress_is_not_authoritative() {
    let mut f = row().split(',').map(str::to_owned).collect::<Vec<_>>();
    f[35] = "0".into();
    assert!(
        parse(&f.join(","), 2, 2, 600000031).is_err(),
        "false observed ingress still displays AVAILABLE"
    );
}
#[test]
fn tp1_refuses_authority_when_a_newer_ingress_generation_is_pending() {
    let mut f = row().split(',').map(str::to_owned).collect::<Vec<_>>();
    f[34] = "2".into();
    assert!(
        parse(&f.join(","), 2, 2, 600000031).is_err(),
        "newer ingress still displays old numerical authority"
    );
}

#[test]
fn position_population_displays_position_weights() {
    let view = TopPositionView {
        revision: 2,
        fingerprint: 2,
        pair: "BTCUSDT".into(),
        generation: 1,
        availability: A::Authoritative,
        values: Some([4.0, 0.4, 0.6]),
        change: Some(3.0),
        change_availability: A::Authoritative,
        provider_age: Some(30),
        receipt_age: Some(20),
        period: 300_000_000,
        periods: 2,
        quality: None,
        blocked: false,
        origin: None,
    };
    let text = lines(100, &view)
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    for label in ["Long positions", "Short positions", "position-weighted"] {
        assert!(
            text.contains(label),
            "missing F3 position semantics: {label}"
        );
    }
    assert!(!text.contains("Long accounts") && !text.contains("Short accounts"));
}
