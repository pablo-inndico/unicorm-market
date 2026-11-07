use super::{
    decode_operator_view,
    rpi_depth::{NormalDepthDisplay, lines},
};

fn appendix(payload: &str) -> String {
    format!(
        "obs1:{}:{}",
        payload.len(),
        payload
            .bytes()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    )
}

fn rpi_row() -> &'static str {
    "r,7,99,4,41,1,777,0,17,19,4321,8765,0,1,3,9,1,1,2,BTCUSDT,4,2,41,900,12,1,44,0.8"
}

fn rpi_row_v2() -> &'static str {
    "r2,7,99,4,41,1,777,0,17,19,4321,8765,0,1,3,9,1,1,2,BTCUSDT,4,2,41,900,12,1,44,0.8,1,456789,1,1000,1,1001,512,7,33,8388608,4096,65536,4,2,1,1,1,1,256,6,29,8388608,8192,131072,3,1,12,345"
}

fn text(lines: Vec<ratatui::text::Line<'static>>) -> String {
    lines
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn rpi_section_decodes_runtime_owned_identity_quality_and_sentinels() {
    let payload = format!("1,1,7,99,1005;{}", rpi_row_v2());
    let (snapshot, rpi, reference, open_interest) =
        decode_operator_view(&appendix(&payload)).expect("RPI appendix");
    assert!(reference.is_none());
    assert!(open_interest.is_none());
    assert_eq!(snapshot.settings_revision, 7);
    let rpi = rpi.expect("RPI section");
    assert_eq!(rpi.settings_revision, 7);
    assert_eq!(rpi.settings_fingerprint, 99);
    assert_eq!(rpi.availability, "RECOVERING");
    assert_eq!(rpi.source_generation, 41);
    assert_eq!(rpi.age_us, Some(777));
    assert_eq!((rpi.retained_bids, rpi.retained_asks), (17, 19));
    assert_eq!((rpi.bid_coverage_bps, rpi.ask_coverage_bps), (4_321, 8_765));
    assert_eq!(rpi.recoveries, 9);
    assert_eq!(rpi.operational.observed_cadence_us, Some(456_789));
    assert_eq!(rpi.operational.best_bid_ticks, Some(1_000));
    assert_eq!(rpi.operational.best_ask_ticks, Some(1_001));
    assert_eq!(
        (
            rpi.operational.ingress.depth,
            rpi.operational.ingress.item_capacity
        ),
        (7, 512)
    );
    assert_eq!(
        (
            rpi.operational.ingress.bytes,
            rpi.operational.ingress.byte_capacity
        ),
        (4_096, 8_388_608)
    );
    assert_eq!(rpi.operational.ingress.drops, 4);
    let recorder = rpi.operational.recorder.expect("recorder pressure");
    assert!(rpi.operational.recorder_enabled);
    assert!(recorder.available);
    assert_eq!((recorder.depth, recorder.item_capacity), (6, 256));
    assert_eq!((recorder.bytes, recorder.byte_capacity), (8_192, 8_388_608));
    assert_eq!((recorder.segments, recorder.records), (12, 345));
    assert_eq!(rpi.limitations[0].code(), 8);
    let identity = rpi.identity.expect("book identity");
    assert_eq!(identity.pair, "BTCUSDT");
    assert_eq!(identity.last_update_id, 900);
    assert_eq!(identity.apply_ordinal, 12);
    assert!(identity.provider_hides_crossed_levels);
    assert_eq!(identity.checksum, 44);
}

#[test]
fn wide_and_compact_rows_keep_normal_and_independent_rpi_authority_visible() {
    let payload = format!("1,1,7,99,1005;{}", rpi_row_v2());
    let (_, rpi, reference, open_interest) =
        decode_operator_view(&appendix(&payload)).expect("RPI appendix");
    assert!(reference.is_none());
    assert!(open_interest.is_none());
    let normal = NormalDepthDisplay {
        source: "BINANCE_FUTURES_PUBLIC",
        pair: "BTCUSDT",
        generation: 3,
        last_sequence: 880,
    };
    let rpi = rpi.expect("RPI row");
    let wide = text(lines(150, &rpi, normal));
    assert!(wide.contains("NORMAL L1000"));
    assert!(wide.contains("BINANCE_FUTURES_PUBLIC"));
    assert!(wide.contains("RPI-INCLUSIVE"));
    assert!(wide.contains("independent · NOT OVERLAY"));
    assert!(wide.contains("gen=41"));
    assert!(wide.contains("last=900"));
    assert!(wide.contains("bids/asks=17/19"));
    assert!(wide.contains("coverage(bps)=4321/8765"));
    assert!(wide.contains("age(us)=777"));
    assert!(wide.contains("recoveries=9"));
    assert!(wide.contains("cadence(us)=456789"));
    assert!(wide.contains("best(ticks)=1000/1001"));
    assert!(wide.contains("items=7/512"));
    assert!(wide.contains("bytes=4096/8388608"));
    assert!(wide.contains("items=6/256"));
    assert!(wide.contains("records=345"));
    assert!(wide.contains("SEQUENCE_GAP"));

    let compact = text(lines(90, &rpi, normal));
    assert!(compact.contains("RPI-INCLUSIVE"));
    assert!(compact.contains("RECOVERING"));
    assert!(compact.contains("g=41/u=900"));
    assert!(compact.contains("b/a=17/19"));
    assert!(compact.contains("age=777"));
    assert!(compact.contains("cad=456789"));
    assert!(compact.contains("top=1000/1001"));
    assert!(compact.contains("in=7/512"));
    assert!(compact.contains("rec=6/256"));
    assert!(compact.contains("SEQUENCE_GAP"));
}

#[test]
fn old_appendix_remains_valid_and_malformed_or_torn_rpi_rows_fail_closed() {
    let (old, rpi, reference, open_interest) =
        decode_operator_view(&appendix("1,1,7,99,1005")).expect("old payload");
    assert_eq!(old.settings_revision, 7);
    assert!(rpi.is_none());
    assert!(reference.is_none());
    assert!(open_interest.is_none());

    let duplicate = format!("1,1,7,99,1005;{};{}", rpi_row(), rpi_row());
    assert!(decode_operator_view(&appendix(&duplicate)).is_err());

    let excessive_coverage = rpi_row().replace("4321,8765", "10001,8765");
    assert!(
        decode_operator_view(&appendix(&format!("1,1,7,99,1005;{excessive_coverage}"))).is_err()
    );

    let torn = rpi_row().replacen("r,7,99", "r,8,99", 1);
    assert!(decode_operator_view(&appendix(&format!("1,1,7,99,1005;{torn}"))).is_err());

    let unknown_state = rpi_row().replacen("r,7,99,4", "r,7,99,9", 1);
    assert!(decode_operator_view(&appendix(&format!("1,1,7,99,1005;{unknown_state}"))).is_err());
}

#[test]
fn unavailable_rpi_keeps_its_runtime_reason_without_inventing_a_book() {
    let reason = "RPI DNS failed: no resolver response";
    let encoded_reason = reason
        .bytes()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let row =
        format!("r,7,99,5,41,0,0,0,0,0,0,0,0,0,0,9,0,0,0,,0,0,0,0,0,0,0,h{encoded_reason}.11");
    let (_, rpi, reference, open_interest) =
        decode_operator_view(&appendix(&format!("1,1,7,99,1005;{row}")))
            .expect("coherent unavailable RPI row");
    assert!(reference.is_none());
    assert!(open_interest.is_none());
    let rpi = rpi.expect("RPI row");
    assert!(rpi.identity.is_none());
    assert_eq!(rpi.transport_failure_reason.as_deref(), Some(reason));
    let rendered = text(lines(
        150,
        &rpi,
        NormalDepthDisplay {
            source: "BINANCE_FUTURES_PUBLIC",
            pair: "BTCUSDT",
            generation: 3,
            last_sequence: 880,
        },
    ));
    assert!(rendered.contains("UNAVAILABLE"));
    assert!(rendered.contains("UNSUPPORTED_ROUTE"));
    assert!(rendered.contains(reason));
    assert!(rendered.contains("no RPI book identity"));
}

#[test]
fn malformed_transport_failure_reasons_fail_closed() {
    for malformed in ["h", "h1", "h4A", "hzz", "hff"] {
        let row = format!("r,7,99,5,41,0,0,0,0,0,0,0,0,0,0,9,0,0,0,,0,0,0,0,0,0,0,{malformed}.11");
        assert!(
            decode_operator_view(&appendix(&format!("1,1,7,99,1005;{row}"))).is_err(),
            "accepted malformed reason {malformed}",
        );
    }
}

#[test]
fn malformed_rpi_operational_pressure_fails_closed() {
    for malformed in [
        rpi_row_v2().replace("512,7,33", "512,34,33"),
        rpi_row_v2().replace("8388608,4096,65536", "8388608,70000,65536"),
        rpi_row_v2().replace(",1,456789,", ",0,456789,"),
        rpi_row_v2().replace(",1,1,1,256,", ",1,0,1,256,"),
    ] {
        assert!(
            decode_operator_view(&appendix(&format!("1,1,7,99,1005;{malformed}"))).is_err(),
            "accepted malformed operational row {malformed}",
        );
    }
}
