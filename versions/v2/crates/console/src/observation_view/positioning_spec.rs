use super::*;
fn section() -> String {
    let fields = vec![
        "ga1".to_owned(),
        "1".into(),
        "7".into(),
        "9".into(),
        "900".into(),
        "3".into(),
        "2".into(),
        "2".into(),
        "1".into(),
        "2".into(),
        "0".into(),
        "100".into(),
        "80".into(),
        "10".into(),
        "0".into(),
        "1".into(),
        2.5f64.to_bits().to_string(),
        0.2f64.to_bits().to_string(),
        0.4f64.to_bits().to_string(),
        "300000000".into(),
        "800".into(),
        "820".into(),
        "810".into(),
        "2".into(),
        "BTCUSDT".into(),
        "1".into(),
        "17".into(),
        "4".into(),
        "890".into(),
        "-".into(),
        "1".into(),
        "2".into(),
        "0".into(),
        "0".into(),
        "1".into(),
        "0".into(),
        "0".into(),
        "32".into(),
        "2".into(),
    ];
    assert_eq!(fields.len(), 39);
    fields.join(",")
}
#[test]
fn projection_keeps_reported_values_ages_counts_and_population_distinct() {
    let view = parse(&section(), 7, 9).unwrap();
    assert_eq!(view.values, Some([2.5, 0.2, 0.4]));
    assert_eq!((view.receipts, view.periods), (2, 1));
    assert_eq!(
        (
            view.provider_age_us,
            view.receipt_age_us,
            view.quality_age_us
        ),
        (Some(100), Some(80), Some(10))
    );
    let lines = lines(110, &view);
    let text = lines
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.as_ref())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("Global accounts"));
    assert!(text.contains("Provider age"));
    assert!(text.contains("Receipt age"));
    assert!(text.contains("2.5000"));
    assert!(text.contains("fraction"));
    assert!(text.contains("periods"));
    assert!(text.contains("Last assessment"));
}
#[test]
fn malformed_foreign_or_noncanonical_projection_is_rejected() {
    let original = section();
    let fields = original.split(',').map(str::to_owned).collect::<Vec<_>>();
    for (index, value) in [
        (1, "2".into()),
        (2, "8".into()),
        (3, "10".into()),
        (10, u64::MAX.to_string()),
        (11, "101".into()),
        (15, "0".into()),
        (16, f64::NAN.to_bits().to_string()),
        (17, 1.1f64.to_bits().to_string()),
        (19, "60000000".into()),
        (22, "821".into()),
        (26, "255".into()),
        (30, "0".into()),
        (33, "33".into()),
    ] {
        let mut bad = fields.clone();
        bad[index] = value;
        assert!(parse(&bad.join(","), 7, 9).is_err(), "field{index}");
    }
    assert!(parse(&(original + ",extra"), 7, 9).is_err());
}
#[test]
fn absent_value_is_rendered_as_unavailable_without_a_zero_substitute() {
    let mut fields = section().split(',').map(str::to_owned).collect::<Vec<_>>();
    fields[9] = "1".into();
    fields[11] = "-".into();
    fields[12] = "-".into();
    fields[15] = "0".into();
    for field in fields.iter_mut().take(24).skip(16) {
        *field = "0".into();
    }
    fields[24] = "-".into();
    let view = parse(&fields.join(","), 7, 9).unwrap();
    assert!(view.values.is_none());
    let text = lines(100, &view)
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.as_ref())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("--"));
    assert!(!text.contains("0.0000"));
}

#[test]
fn optional_section_uses_the_real_frame_parser_and_rejects_duplicates() {
    let frame = |payload: String| {
        let hex = payload
            .bytes()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        format!("obs1:{}:{hex}", payload.len())
    };
    let payload = format!("1,1,7,9,900;{}", section());
    let (view, _, _, _) =
        crate::observation_view::parser::decode_operator_view(&frame(payload.clone())).unwrap();
    assert!(view.global_account.is_some());
    assert!(
        crate::observation_view::parser::decode_operator_view(&frame(format!(
            "{payload};{}",
            section()
        )))
        .is_err()
    );
    let (old, _, _, _) =
        crate::observation_view::parser::decode_operator_view(&frame("1,1,7,9,900".to_owned()))
            .unwrap();
    assert!(old.global_account.is_none());
}
