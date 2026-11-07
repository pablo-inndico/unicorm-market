use super::{lines, parse};

fn legacy() -> String {
    format!(
        "oi1,1,7,99,1,{},3,4,100,5,1000,1000,0,24,q,4,0,0,0,100,1000,0,16,1,2,2,-,m,4,4,{},1000,1,{},100,5,2,-,m,11,9,{},1000,1,{},100,5,2,-,h,1,3,30,29,1,30,100,3,25,s,2,0,0,0,1,0,25",
        42.5_f64.to_bits(),
        v2_runtime_core::MeasurementUnit::Ratio.code(),
        2.0_f64.to_bits(),
        v2_runtime_core::MeasurementUnit::QuoteAmount.code(),
        4250.0_f64.to_bits()
    )
}
fn frame(
    id: &str,
    state: u8,
    persisted: u64,
    dropped: u64,
    lifecycle: u8,
    available: u8,
) -> String {
    format!(
        "{},x,50,300000000,2,3,4,5,d,{state},{id},6,{persisted},{dropped},{lifecycle},{available}",
        legacy().replacen("oi1,1", "oi1,3", 1)
    )
}
fn text(value: &str) -> String {
    lines(&parse(value, 7, 99).expect("valid dataset companion"))
        .into_iter()
        .flat_map(|line| line.spans)
        .map(|span| span.content.into_owned())
        .collect()
}

#[test]
fn linked_identity_and_capture_counts_do_not_relabel_cumulative_history() {
    let rendered = text(&frame("capture-b", 6, 2, 3, 2, 1));
    assert!(rendered.contains("capture-b"));
    assert!(rendered.contains("settings 7/0000000000000063"));
    assert!(rendered.contains("family HistoricalOpenInterest"));
    assert!(rendered.contains("capture persisted 2"));
    assert!(rendered.contains("capture dropped 3"));
    assert!(rendered.contains("History summary"));
    assert!(
        rendered.contains("persisted     29"),
        "keep cumulative summary separate"
    );
}

#[test]
fn legacy_frames_have_no_fabricated_identity_and_disabled_frames_are_not_attached() {
    assert!(text(&legacy()).contains("identity unavailable · legacy schema"));
    let disabled = text(&frame("", 1, 0, 0, 0, 0));
    assert!(disabled.contains("RECORDING_DISABLED"));
    assert!(disabled.contains("NOT_ATTACHED"));
    assert!(!disabled.contains("NEVER_STARTED"));
}

#[test]
fn valid_single_hyphen_id_is_distinct_from_absence_and_ready_does_not_invent_rows() {
    let ready = text(&frame("-", 6, 0, 0, 2, 1));
    assert!(ready.contains("capture=-"));
    assert!(ready.contains("READY"));
    assert!(ready.contains("capture persisted 0"));
    assert!(!ready.contains("NOT_ATTACHED"));
}

#[test]
fn dataset_companion_rejects_unknown_and_incoherent_fields() {
    for value in [
        frame("", 6, 0, 0, 2, 1),
        frame("a/b", 6, 0, 0, 2, 1),
        frame(&"a".repeat(129), 6, 0, 0, 2, 1),
        frame("a", 7, 0, 0, 2, 1),
        frame("a", 6, 0, 0, 4, 1),
        frame("a", 6, 0, 0, 2, 2),
        frame("a", 6, 0, 0, 0, 1),
        frame("a", 1, 0, 0, 2, 1),
        frame("", 4, 1, 0, 0, 0),
        frame("a", 6, 0, 0, 2, 1).replacen(",d,6,a,6", ",d,6,a,5", 1),
    ] {
        assert!(
            parse(&value, 7, 99).is_err(),
            "accepted invalid companion {value}"
        );
    }
    assert!(parse(&format!("{},0", frame("a", 6, 0, 0, 2, 1)), 7, 99).is_err());
}
