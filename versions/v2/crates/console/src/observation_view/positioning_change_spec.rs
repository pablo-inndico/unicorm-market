use super::*;
use v2_market_observation::{LimitationCode as L, ObservationAvailability as A};
const P: u64 = 300_000_000;
const AT: u64 = 2 * P + 30;
fn bits(s: v2_market_observation::LimitationSet) -> u64 {
    s.iter().fold(0, |b, c| b | (1u64 << (c.code() - 1)))
}
pub(super) fn sections() -> (String, Vec<String>) {
    let mut raw = vec!["0".to_owned(); 39];
    for (i, value) in [
        (0, "ga1"),
        (1, "1"),
        (2, "1"),
        (3, "2"),
        (5, "1"),
        (6, "2"),
        (7, "2"),
        (8, "2"),
        (9, "2"),
        (11, "30"),
        (12, "20"),
        (13, "-"),
        (15, "1"),
        (24, "BTCUSDT"),
        (29, "-"),
    ] {
        raw[i] = value.into();
    }
    for (i, value) in [
        (4, AT),
        (16, 4.0f64.to_bits()),
        (18, 1.0f64.to_bits()),
        (19, P),
        (20, 2 * P),
        (21, 2 * P + 10),
        (22, 2 * P + 1),
        (23, 2),
    ] {
        raw[i] = value.to_string();
    }
    let mut gc = vec!["0".to_owned(); 28];
    for (i, value) in [
        (0, "gc1"),
        (1, "1"),
        (2, "1"),
        (3, "2"),
        (5, "1"),
        (6, "2"),
        (7, "6"),
        (8, "6"),
        (9, "ratio"),
        (11, "2"),
        (13, "1"),
        (14, "1"),
        (16, "2"),
        (17, "1"),
        (19, "1"),
        (21, "1"),
        (23, "1"),
        (25, "BTCUSDT"),
        (26, "1"),
        (27, "1"),
    ] {
        gc[i] = value.into();
    }
    for (i, value) in [
        (4, AT),
        (10, P),
        (15, 3.0f64.to_bits()),
        (18, P),
        (20, 1.0f64.to_bits()),
        (22, 2 * P),
        (24, 4.0f64.to_bits()),
    ] {
        gc[i] = value.to_string();
    }
    (raw.join(","), gc)
}
pub(super) fn parse_gc(raw: &str, gc: &[String]) -> Result<ChangeView, String> {
    parse(&gc.join(","), raw, 1, 2, AT + 10)
}
fn frame(body: &str) -> String {
    let hex = body.bytes().map(|b| format!("{b:02x}")).collect::<String>();
    format!("obs1:{}:{hex}", body.len())
}
fn text(lines: &[Line<'_>]) -> String {
    lines
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.as_ref())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}
#[test]
fn gc1_preserves_supplied_numbers_periods_revisions_and_aligned_passive_rows() {
    let (raw, mut gc) = sections();
    gc[15] = 2.25f64.to_bits().to_string();
    let view = parse_gc(&raw, &gc).unwrap();
    assert_eq!(view.value_bits, Some(2.25f64.to_bits()));
    assert_eq!(view.previous.unwrap().end_us, P);
    assert_eq!(view.current.unwrap().revision, 1);
    assert_eq!(view.ordinal, Some(2));
    let rows = lines(110, Some(&view));
    let display = text(&rows);
    for token in [
        "Global account change",
        "2.2500",
        "ratio",
        "RatioChangeV1",
        "300000000",
    ] {
        assert!(display.contains(token), "missing {token}: {display}");
    }
    assert!(rows.iter().any(|r| {
        r.spans
            .iter()
            .any(|s| s.style.fg == Some(ratatui::style::Color::Green))
    }));
    let row = rows
        .iter()
        .find(|r| text(std::slice::from_ref(r)).contains("Change value"))
        .unwrap();
    assert_eq!(
        row.width(),
        lines(110, Some(&view))
            .iter()
            .find(|r| text(std::slice::from_ref(r)).contains("Formula"))
            .unwrap()
            .width()
    );
    assert!(text(&lines(45, Some(&view))).contains("Change value:"));
}
#[test]
fn gc1_validates_closed_protocol_canonical_absences_identity_clocks_and_bits() {
    let (raw, gc) = sections();
    for (i, value) in [
        (1, "2".into()),
        (2, "2".into()),
        (3, "3".into()),
        (4, (AT + 1).to_string()),
        (5, "2".into()),
        (6, "0".into()),
        (7, "5".into()),
        (8, "5".into()),
        (9, "fraction".into()),
        (10, "1".into()),
        (11, "9".into()),
        (12, u64::MAX.to_string()),
        (13, "255".into()),
        (14, "0".into()),
        (15, f64::NAN.to_bits().to_string()),
        (16, "1".into()),
        (17, "0".into()),
        (18, (P - 1).to_string()),
        (19, "0".into()),
        (19, "3".into()),
        (20, 0.0f64.to_bits().to_string()),
        (21, "0".into()),
        (22, (2 * P + 1).to_string()),
        (23, "0".into()),
        (23, "3".into()),
        (24, 5.0f64.to_bits().to_string()),
        (25, "ETHUSDT".into()),
        (26, "2".into()),
        (27, "0".into()),
        (27, "2".into()),
        (6, "02".into()),
    ] {
        let mut bad = gc.clone();
        bad[i] = value;
        assert!(parse_gc(&raw, &bad).is_err(), "GC1 field{i}");
    }
    assert!(parse(&(gc.join(",") + ",extra"), &raw, 1, 2, AT + 10).is_err());
    assert!(parse(&gc.join(","), &raw, 1, 2, AT - 1).is_err());
    let mut r = raw.split(',').collect::<Vec<_>>();
    let mut more = gc.clone();
    r[6..9].fill("3");
    more[16] = "3".into();
    assert!(parse_gc(&r.join(","), &more).is_err());
}
#[test]
fn gc1_frame_rejects_duplicate_or_orphan_and_old_peers_show_explicit_omission() {
    let (raw, gc) = sections();
    let gc = gc.join(",");
    let decode = super::super::parser::decode_operator_view;
    let head = format!("1,1,1,2,{}", AT + 10);
    let (view, _, _, _) = decode(&frame(&format!("{head};{gc};{raw}"))).unwrap();
    assert!(view.global_account_change.is_some());
    assert!(decode(&frame(&format!("{head};{raw};{gc};{gc}"))).is_err());
    assert!(decode(&frame(&format!("{head};{gc}"))).is_err());
    let (old, _, _, _) = decode(&frame(&format!("{head};{raw}"))).unwrap();
    assert!(old.global_account_change.is_none());
    assert!(text(&lines(100, None)).contains("Change not published"));
}
#[test]
fn gc1_gate_suppression_renders_supplied_states_without_a_zero_or_number_resurrection() {
    let (raw, original) = sections();
    for (state, loss, color) in [
        (A::Warming, false, ratatui::style::Color::Yellow),
        (A::Unavailable, true, ratatui::style::Color::Red),
    ] {
        let mut r = raw.split(',').map(str::to_owned).collect::<Vec<_>>();
        let mut gc = original.clone();
        let limits = if loss {
            L::AdmissionLoss
        } else {
            L::SourceUnavailable
        };
        let mut set = v2_market_observation::LimitationSet::default();
        set.insert(limits);
        r[9] = state.code().to_string();
        r[10] = bits(set).to_string();
        set.insert(L::SourceUnavailable);
        gc[11] = state.code().to_string();
        gc[12] = bits(set).to_string();
        gc[13] = "9".into();
        gc[14] = "0".into();
        gc[15] = "0".into();
        if loss {
            gc[27] = "0".into();
        } else {
            gc[26] = "2".into();
        }
        let view = parse_gc(&r.join(","), &gc).unwrap();
        assert!(view.value_bits.is_none());
        let rows = lines(100, Some(&view));
        assert!(!text(&rows).contains("0.0000"));
        assert!(
            rows.iter()
                .any(|r| r.spans.iter().any(|s| s.style.fg == Some(color)))
        );
    }
}

#[test]
fn gc1_canonical_missing_predecessor_retains_current_fact_without_inventing_a_value() {
    let (raw, mut gc) = sections();
    let mut r = raw.split(',').map(str::to_owned).collect::<Vec<_>>();
    r[8] = "1".into();
    gc[11] = "1".into();
    let mut limits = v2_market_observation::LimitationSet::default();
    limits.insert(L::NotComparablePeriod);
    gc[12] = bits(limits).to_string();
    gc[13] = "2".into();
    gc[14] = "0".into();
    gc[15] = "0".into();
    gc[16] = "1".into();
    for field in &mut gc[17..21] {
        *field = "0".into();
    }
    let view = parse_gc(&r.join(","), &gc).unwrap();
    assert!(view.previous.is_none());
    assert!(view.value_bits.is_none());
    assert!(view.current.is_some());
    gc[18] = "1".into();
    assert!(parse_gc(&r.join(","), &gc).is_err());
}

#[test]
fn gc1_representable_exhaustion_retains_absent_ordinal_and_supplied_reason() {
    let (raw, mut gc) = sections();
    gc[6] = "-".into();
    gc[11] = "5".into();
    let mut limits = v2_market_observation::LimitationSet::default();
    limits.insert(L::ArithmeticOverflow);
    gc[12] = bits(limits).to_string();
    gc[13] = "8".into();
    gc[14] = "0".into();
    gc[15] = "0".into();
    let view = parse_gc(&raw, &gc).unwrap();
    assert_eq!(view.ordinal, None);
    assert_eq!(view.reason.code(), 8);
    assert!(view.value_bits.is_none());
    assert!(text(&lines(100, Some(&view))).contains("Counter exhausted"));
}

#[test]
fn gc1_gap_preserves_the_domain_shape_with_a_discarded_predecessor() {
    let (raw, mut gc) = sections();
    gc[11] = "1".into();
    let mut limits = v2_market_observation::LimitationSet::default();
    limits.insert(L::NotComparablePeriod);
    gc[12] = bits(limits).to_string();
    gc[13] = "3".into();
    gc[14] = "0".into();
    gc[15] = "0".into();
    for f in &mut gc[17..21] {
        *f = "0".into();
    }
    let view = parse_gc(&raw, &gc).unwrap();
    assert!(view.previous.is_none());
    assert!(view.current.is_some());
    assert_eq!(view.periods, 2);
    assert_eq!(view.reason.code(), 3);
}
