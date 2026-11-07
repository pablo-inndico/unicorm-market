use v2_runtime_core::MeasurementUnit;

use super::open_interest::{lines, parse};

fn section(relative: f64) -> String {
    format!(
        "oi1,1,7,99,1,{},3,4,100,5,1000,1000,0,24,q,4,0,0,0,100,1000,0,16,1,2,2,-,m,4,4,{},1000,1,{},100,5,2,-,m,11,9,{},1000,1,{},100,5,2,-,h,1,3,30,29,1,30,100,3,25,s,2,0,0,0,1,0,25",
        42.5_f64.to_bits(),
        MeasurementUnit::Ratio.code(),
        relative.to_bits(),
        MeasurementUnit::QuoteAmount.code(),
        4250.0_f64.to_bits(),
    )
}

fn section_v2(relative: f64) -> String {
    format!(
        "{},x,50,300000000,2,3,4,5",
        section(relative).replacen("oi1,1", "oi1,2", 1)
    )
}

#[test]
fn strict_open_interest_section_keeps_history_values_out_of_the_operator_view() {
    let view = parse(&section(2.0), 7, 99).expect("valid OI section");
    let rendered = lines(&view)
        .into_iter()
        .flat_map(|line| line.spans)
        .map(|span| span.content.into_owned())
        .collect::<String>();

    assert!(rendered.contains("42.5000 compat.base"));
    assert!(rendered.contains("Relative change"));
    assert!(rendered.contains("received     30"));
    assert!(rendered.contains("persisted     29"));
    assert!(!rendered.contains("provider_reported_value"));
}

#[test]
fn open_interest_metric_domain_and_settings_identity_fail_closed() {
    assert!(parse(&section(-1.01), 7, 99).is_err());
    assert!(parse(&section(2.0), 8, 99).is_err());
}

#[test]
fn schema_two_adds_history_freshness_and_dispositions_without_breaking_schema_one() {
    let legacy = parse(&section(2.0), 7, 99).expect("legacy OI section");
    let legacy_rendered = lines(&legacy)
        .into_iter()
        .flat_map(|line| line.spans)
        .map(|span| span.content.into_owned())
        .collect::<String>();
    assert!(legacy_rendered.contains("duplicate      0"));

    let current = parse(&section_v2(2.0), 7, 99).expect("schema-two OI section");
    let rendered = lines(&current)
        .into_iter()
        .flat_map(|line| line.spans)
        .map(|span| span.content.into_owned())
        .collect::<String>();
    assert!(rendered.contains("cadence"));
    assert!(rendered.contains("300000 ms"));
    assert!(rendered.contains("duplicate      2"));
    assert!(rendered.contains("changed      3"));
    assert!(rendered.contains("regression      4"));
    assert!(rendered.contains("settings mismatch      5"));
}

#[test]
fn open_interest_operator_schema_rejects_unknown_lengths_and_inactive_extension_values() {
    assert!(parse(&section_v2(2.0).replacen("oi1,2", "oi1,3", 1), 7, 99).is_err());
    assert!(parse(&format!("{},0", section_v2(2.0)), 7, 99).is_err());

    let inactive = section_v2(2.0).replacen(",h,1,3,30", ",h,0,3,30", 1);
    assert!(parse(&inactive, 7, 99).is_err());
}

fn rendered(section: &str) -> Vec<String> {
    lines(&parse(section, 7, 99).expect("valid OI fixture"))
        .into_iter()
        .map(|line| {
            line.spans
                .into_iter()
                .map(|span| span.content.into_owned())
                .collect()
        })
        .collect()
}

fn changed(section: &str, changes: &[(usize, &str)]) -> String {
    let mut fields = section.split(',').map(str::to_owned).collect::<Vec<_>>();
    for (index, value) in changes {
        fields[*index] = (*value).to_owned();
    }
    fields.join(",")
}

#[test]
fn unavailable_metrics_show_their_own_supplied_reasons_and_no_invented_value() {
    for frame in [section(2.0), section_v2(2.0)] {
        let frame = changed(
            &frame,
            &[
                (32, "0"),
                (33, "0"),
                (36, "5"),
                (37, "13"),
                (43, "0"),
                (44, "0"),
                (47, "5"),
                (48, "30.24"),
            ],
        );
        let rows = rendered(&frame);
        let relative = rows
            .iter()
            .find(|row| row.contains("Relative change"))
            .unwrap();
        assert!(relative.contains("UNAVAILABLE"));
        assert!(relative.contains("13 Zero denominator"));
        assert!(!relative.contains("2.000000"));
        let marked = rows
            .iter()
            .find(|row| row.contains("V2 marked amount"))
            .unwrap();
        assert!(marked.contains("30 Missing reference price"));
        assert!(marked.contains("24 Provider unit not explicit"));
        assert!(!marked.contains("4250.000000"));
    }
}

#[test]
fn source_and_combined_dataset_readiness_reasons_remain_separate() {
    let rows = rendered(&changed(&section_v2(2.0), &[(58, "25.27"), (66, "23.9")]));
    let source = rows
        .iter()
        .find(|row| row.contains("History source"))
        .unwrap();
    assert!(source.contains("23 Source saturated"));
    assert!(source.contains("9 Admission loss"));
    assert!(!source.contains("Recording disabled"));
    let dataset = rows
        .iter()
        .find(|row| row.contains("History summary"))
        .unwrap();
    assert!(dataset.contains("27 Recording disabled"));
    assert!(dataset.contains("25 Dataset only"));
}

#[test]
fn current_quantity_is_explicitly_a_compatibility_interpretation() {
    let rows = rendered(&section(2.0));
    let current = rows
        .iter()
        .find(|row| row.contains("Current provider"))
        .unwrap();
    assert!(current.contains("compat.base"));
    assert!(current.contains("24 Provider unit not explicit"));
}

#[test]
fn absent_current_sample_does_not_hide_source_unavailability_as_warming() {
    let mut changes = (5..13).map(|index| (index, "0")).collect::<Vec<_>>();
    changes.extend([(4, "0"), (25, "5"), (26, "21")]);
    let rows = rendered(&changed(&section(2.0), &changes));
    let current = rows
        .iter()
        .find(|row| row.contains("Current provider"))
        .unwrap();
    assert!(current.contains("no accepted sample"));
    assert!(current.contains("source UNAVAILABLE"));
    assert!(!current.contains("WARMING"));
}

#[test]
fn every_supported_limitation_has_a_human_readable_label_and_unknowns_fail_closed() {
    for limitation in v2_market_observation::LimitationCode::ALL {
        let codes = limitation.code().to_string();
        let rows = rendered(&changed(&section(2.0), &[(37, &codes)]));
        let relative = rows
            .iter()
            .find(|row| row.contains("Relative change"))
            .unwrap();
        assert!(
            relative.contains(&format!("{} ", limitation.code())),
            "missing labelled reason {limitation:?}"
        );
    }
    assert!(parse(&changed(&section(2.0), &[(66, "999")]), 7, 99).is_err());
}

#[test]
fn online_values_share_aligned_value_columns_and_snapshot_state_colors() {
    let frame = section(2.0);
    let view = parse(&frame, 7, 99).unwrap();
    let rows = rendered(&frame);
    let end = |label: &str, value: &str| {
        let row = rows.iter().find(|row| row.contains(label)).unwrap();
        row.find(value).unwrap() + value.len()
    };
    assert_eq!(
        end("Current provider", "42.5000"),
        end("Relative change", "2.000000")
    );
    assert_eq!(
        end("Relative change", "2.000000"),
        end("V2 marked amount", "4250.000000")
    );
    let green = lines(&view)
        .into_iter()
        .flat_map(|row| row.spans)
        .any(|span| {
            span.content.contains("AUTHORITATIVE")
                && span.style.fg == Some(ratatui::style::Color::Green)
        });
    assert!(green, "render the supplied authoritative state in green");
}
