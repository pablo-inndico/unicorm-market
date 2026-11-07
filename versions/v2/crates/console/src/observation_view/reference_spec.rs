use super::{decode_operator_view, model::ObservationFamilyRow, reference};
use v2_market_observation::{ObservationAvailability, ObservationFamily};

#[test]
fn reference_section_separates_direct_provider_metric_and_quality_rows() {
    let section = section(7, 99, false);
    let view = reference::parse(&section, 7, 99).expect("valid reference section");
    assert_eq!(view.direct.len(), 2);
    assert_eq!(view.provider.len(), 6);
    assert_eq!(view.metrics.len(), 3);
    assert_eq!(view.quality.len(), 2);

    let wide = text(reference::lines(150, &view, &quality_rows()));
    assert!(wide.contains("DIRECT PRICE FACTS · DIRECT_MARKET_EVENT"));
    assert!(wide.contains("BINANCE AGGREGATES · PROVIDER_AGGREGATE_SAMPLE"));
    assert!(wide.contains("V2 METRICS · V2_DERIVED_METRIC"));
    assert!(wide.contains("REFERENCE QUALITY · OPERATIONAL METADATA"));
    assert!(wide.contains("Spot executed"));
    assert!(wide.contains("101.25000000 quote/base"));
    assert!(wide.contains("BINANCE/SPOT"));
    assert!(wide.contains("Provider aggregated execution"));
    assert!(wide.contains("Perpetual executed"));
    assert!(wide.contains("UNAVAILABLE"));
    assert!(wide.contains("not observed"));
    assert!(wide.contains("Mark price"));
    assert!(wide.contains("Current funding"));
    assert!(wide.contains("Spot/perpetual basis"));
    assert!(wide.contains("Payload identity missing"));
    assert!(wide.contains("cadence=1234"));
    assert!(wide.contains("coverage=5/7 complete/retained"));
    assert!(wide.contains("RATE_LIMITED"));
    assert!(!wide.contains("ProviderNotReported"));
    assert!(wide.contains("requests=7"));
    assert!(wide.contains("queue=1/4"));
    assert!(wide.contains("SATURATED"));
    assert!(wide.contains("OutputSaturated"));
}

#[test]
fn compact_reference_projection_keeps_source_value_age_and_primary_reason() {
    let view = reference::parse(&section(7, 99, false), 7, 99).unwrap();
    let compact = text(reference::lines(96, &view, &quality_rows()));
    assert!(compact.contains("DIRECT · exchange observations"));
    assert!(compact.contains("Spot executed"));
    assert!(compact.contains("BINANCE/SPOT"));
    assert!(compact.contains("age=100"));
    assert!(compact.contains("Provider aggregated execution"));
    assert!(compact.contains("V2 METRICS · calculated once by runtime"));
    assert!(compact.contains("UNAVAILABLE"));
    assert!(compact.contains("Payload identity missing"));
}

#[test]
fn reference_section_rejects_length_schema_identity_duplicates_and_missing_rows() {
    let valid = section(7, 99, false);
    assert!(reference::parse(&valid.replacen("ref1,", "ref2,", 1), 7, 99).is_err());
    assert!(reference::parse(&valid.replacen("ref1,", "ref1,999,", 1), 7, 99).is_err());
    assert!(reference::parse(&section(8, 99, false), 7, 99).is_err());
    assert!(reference::parse(&section(7, 99, true), 7, 99).is_err());

    let nested = nested_payload(7, 99);
    let incomplete = nested
        .split(';')
        .filter(|row| !row.starts_with("p,6,"))
        .collect::<Vec<_>>()
        .join(";");
    assert!(reference::parse(&frame(&incomplete), 7, 99).is_err());
}

#[test]
fn reference_section_rejects_non_causal_cross_pair_and_missing_funding_values() {
    let nested = nested_payload(7, 99);
    let non_causal = nested.replacen(",12,920,920;", ",12,921,920;", 1);
    assert!(reference::parse(&frame(&non_causal), 7, 99).is_err());

    let cross_pair = nested.replacen("BTCUSDT", "ETHUSDT", 1);
    assert!(reference::parse(&frame(&cross_pair), 7, 99).is_err());

    let missing_funding = nested.replacen(
        &format!("p,4,1,2,1,1,{}", 0.0001_f64.to_bits()),
        "p,4,1,2,1,0,0",
        1,
    );
    assert!(reference::parse(&frame(&missing_funding), 7, 99).is_err());

    let invalid_coverage = nested.replacen(",2,1,7,5,16,", ",2,1,5,7,16,", 1);
    assert!(reference::parse(&frame(&invalid_coverage), 7, 99).is_err());

    let invalid_quality_state = nested.replacen("q,11,1,4,1,4,8,", "q,11,1,4,1,2,8,", 1);
    assert!(reference::parse(&frame(&invalid_quality_state), 7, 99).is_err());

    let invalid_quality_route = nested.replacen("BTCUSDT,9,2,3,13", "BTCUSDT,10,2,3,13", 1);
    assert!(reference::parse(&frame(&invalid_quality_route), 7, 99).is_err());

    let incomplete_quality = nested
        .split(';')
        .filter(|row| !row.starts_with("q,12,"))
        .collect::<Vec<_>>()
        .join(";");
    assert!(reference::parse(&frame(&incomplete_quality), 7, 99).is_err());
}

#[test]
fn reference_quality_rejects_closed_contract_violations() {
    let nested = nested_payload(7, 99);
    let corrupt = [
        nested.replacen("q,11,1,4,1,4,8,", "q,11,1,4,1,3,8,", 1),
        nested.replacen("q,12,1,4,1,5,11,", "q,12,1,4,1,3,11,", 1),
        nested.replacen("BTCUSDT,9,2,3,13", "BTCUSDT,9,1,3,13", 1),
        nested.replacen("BTCUSDT,9,2,3,13", "BTCUSDT,9,2,0,13", 1),
    ];
    let rejected = corrupt.map(|value| reference::parse(&frame(&value), 7, 99).is_err());
    assert_eq!(rejected, [true; 4]);
}

#[test]
fn reference_section_accepts_legacy_payload_without_quality_rows() {
    let legacy = nested_payload(7, 99)
        .split(';')
        .filter(|row| !row.starts_with("q,"))
        .collect::<Vec<_>>()
        .join(";");
    let view = reference::parse(&frame(&legacy), 7, 99).expect("legacy reference section");
    assert!(view.quality.is_empty());
}

#[test]
fn outer_observation_frame_keeps_reference_optional_unique_and_versioned() {
    let legacy = outer_frame("1,1,7,99,1000");
    let (_, _, reference, open_interest) = decode_operator_view(&legacy).expect("legacy appendix");
    assert!(reference.is_none());
    assert!(open_interest.is_none());

    let section = section(7, 99, false);
    let with_reference = outer_frame(&format!("1,1,7,99,1000;{section}"));
    let (_, _, reference, open_interest) =
        decode_operator_view(&with_reference).expect("reference appendix");
    assert_eq!(reference.expect("reference view").direct.len(), 2);
    assert!(open_interest.is_none());

    let duplicate = outer_frame(&format!("1,1,7,99,1000;{section};{section}"));
    assert!(decode_operator_view(&duplicate).is_err());
    let unknown = outer_frame(&format!(
        "1,1,7,99,1000;{}",
        section.replacen("ref1,", "ref2,", 1)
    ));
    assert!(decode_operator_view(&unknown).is_err());
}

fn section(revision: u64, fingerprint: u64, duplicate: bool) -> String {
    let mut nested = nested_payload(revision, fingerprint);
    if duplicate {
        let direct = nested
            .split(';')
            .find(|row| row.starts_with("d,1,"))
            .unwrap()
            .to_owned();
        nested.push(';');
        nested.push_str(&direct);
    }
    frame(&nested)
}

fn frame(nested: &str) -> String {
    format!(
        "ref1,{},{}",
        nested.len(),
        nested
            .bytes()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    )
}

fn outer_frame(body: &str) -> String {
    format!(
        "obs1:{}:{}",
        body.len(),
        body.bytes()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    )
}

fn nested_payload(revision: u64, fingerprint: u64) -> String {
    let price = 101.25_f64.to_bits();
    let quantity = 2.5_f64.to_bits();
    let mark = 102.5_f64.to_bits();
    let funding = 0.0001_f64.to_bits();
    let metric = 1.25_f64.to_bits();
    format!(
        concat!(
            "1,{revision},{fingerprint},1000;",
            "d,1,1,1,1,{price},{quantity},1,100,1234,2,1,7,5,16,1,1,BTCUSDT,2,2,3,11,900,900;",
            "d,2,1,1,0,0,0,0,0,1234,2,1,7,5,-,0,0,-,0,0,0,0,0,0;",
            "p,1,1,2,1,1,{mark},0,0,0,0,0,0,0,0,0,0,80,1234,2,1,4,3,-,1,2,BTCUSDT,5,2,3,12,920,920;",
            "p,2,1,2,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1234,2,1,4,3,-,0,0,-,0,0,0,0,0,0;",
            "p,3,1,2,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1234,2,1,4,3,-,0,0,-,0,0,0,0,0,0;",
            "p,4,1,2,1,1,{funding},0,0,0,0,0,0,0,0,3600000000,1,80,1234,2,1,4,3,-,1,2,BTCUSDT,5,2,3,12,920,920;",
            "p,5,1,2,0,0,0,0,0,0,0,0,0,0,0,0,0,0,300000000,1,0,0,0,-,0,0,-,0,0,0,0,0,0;",
            "p,6,1,2,0,0,0,0,0,0,0,0,0,0,0,0,0,0,60000000,5,0,0,0,-,0,0,-,0,0,0,0,0,0;",
            "m,2,1,3,2,bps,600000000,1,{metric},950,50,2,16;",
            "m,3,1,3,3,bps,600000000,0,0,950,50,5,1;",
            "m,10,1,3,8,bps,300000000,0,0,0,0,5,20;",
            "q,11,1,4,1,4,8,7,42,3,1,4,0,500000,80,5,1,2,BTCUSDT,9,2,3,13,920,920;",
            "q,12,1,4,1,5,11,8,0,0,32,32,9,0,70,23,1,2,BTCUSDT,10,2,4,14,930,930"
        ),
        revision = revision,
        fingerprint = fingerprint,
        price = price,
        quantity = quantity,
        mark = mark,
        funding = funding,
        metric = metric,
    )
}

fn quality_rows() -> Vec<ObservationFamilyRow> {
    [
        (ObservationFamily::ReferencePrice, "AUTHORITATIVE", 1_234),
        (ObservationFamily::FundingPolicy, "WARMING", 0),
        (ObservationFamily::ProviderBasis, "UNAVAILABLE", 0),
    ]
    .into_iter()
    .map(|(family, availability, cadence)| ObservationFamilyRow {
        family,
        generation: 1,
        last_sequence: 1,
        observed: usize::from(cadence > 0) as u64,
        lost: 0,
        last_receive_time_us: 900,
        availability,
        queue_capacity: 32,
        queue_depth: 0,
        queue_high_water: 1,
        loss_boundaries: 0,
        lineage_overflow: 0,
        coalesced: 0,
        freshness_us: 100,
        observed_cadence_us: cadence,
        recoveries: 0,
        queue_age_us: 0,
        queue_age_max_us: 0,
        processing_latency_us: 0,
        processing_latency_max_us: 0,
        fair_service_turns: 1,
        recorder_queue_capacity: 32,
        recorder_queue_depth: 0,
        recorder_queue_high_water: 1,
        recorder_drops: 0,
        recorder_segments: 1,
        recorder_records: 1,
        recorder_available: true,
        limitations: if family == ObservationFamily::ProviderBasis {
            vec![v2_market_observation::LimitationCode::RateLimited.code()]
        } else {
            Vec::new()
        },
    })
    .collect()
}

fn text(lines: Vec<ratatui::text::Line<'static>>) -> String {
    lines
        .into_iter()
        .map(|line| line.to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn availability_codes_used_by_reference_rows_match_the_domain_contract() {
    assert_eq!(ObservationAvailability::Authoritative.code(), 2);
    assert_eq!(ObservationAvailability::Unavailable.code(), 5);
}
