use super::*;
use crate::{
    OperatorCommand, OperatorPort, OperatorSnapshot, decode_observation_controls,
    decode_observation_switch, encode_observation_controls, encode_observation_switch,
};

fn view() -> ObservationControlsView {
    ObservationControlsView {
        schema_version: 1,
        assessed_at_us: 42,
        session: SessionState::Closed,
        runtime_supported: true,
        capture_enabled: false,
        staged_enabled: [true, false, true, false, true, false, true],
        applied_schema_version: Some(7),
        applied_revision: Some(99),
        applied_fingerprint: Some(u64::MAX),
        applied_enabled: Some([false; 7]),
    }
}
#[test]
fn applied_and_unapplied_views_roundtrip_without_settings_or_base_wire_changes() {
    let mut v = view();
    for applied in [true, false] {
        if !applied {
            v.applied_schema_version = None;
            v.applied_revision = None;
            v.applied_fingerprint = None;
            v.applied_enabled = None;
        }
        let wire = encode_observation_controls(&v).unwrap();
        assert!(wire.len() <= crate::OBSERVATION_CONTROLS_WIRE_MAX_BYTES);
        assert_eq!(wire.split('|').count(), 11);
        assert_eq!(decode_observation_controls(&wire).unwrap(), v);
    }
}
#[test]
fn malformed_or_incoherent_views_never_become_current_policy() {
    let original = encode_observation_controls(&view()).unwrap();
    for (field, bad) in [
        (0, "OC2"),
        (1, "2"),
        (2, "-1"),
        (3, "X"),
        (4, "true"),
        (5, "2"),
        (6, "00000000"),
        (6, "000000x"),
        (7, "0"),
        (8, "0"),
        (9, "-"),
        (10, "-"),
    ] {
        let mut fields: Vec<_> = original.split('|').collect();
        fields[field] = bad;
        assert!(
            decode_observation_controls(&fields.join("|")).is_err(),
            "field{field}={bad}"
        );
    }
    for bad in [
        format!("{original}|extra"),
        "x".repeat(513),
        original.replace("OC1", "ÓC1"),
    ] {
        assert!(decode_observation_controls(&bad).is_err());
    }
    let mut v = view();
    v.applied_enabled = None;
    assert!(encode_observation_controls(&v).is_err());
}
#[test]
fn seven_edit_tokens_are_closed_and_distinct() {
    let expected = [
        "OBS_TRADES_TOGGLE",
        "OBS_RPI_TOGGLE",
        "OBS_REFERENCE_TOGGLE",
        "OBS_OI_TOGGLE",
        "OBS_LIQUIDATIONS_TOGGLE",
        "OBS_HISTORY_TOGGLE",
        "OBS_DISPLAY_TOGGLE",
    ];
    for (edit, token) in ObservationSwitch::ALL.into_iter().zip(expected) {
        assert_eq!(encode_observation_switch(edit), token);
        assert_eq!(decode_observation_switch(token), Some(edit));
        assert_eq!(decode_observation_switch(&format!("{token}\n")), None);
    }
    assert_eq!(decode_observation_switch("OBS_UNKNOWN_TOGGLE"), None);
}
struct OldPort;
impl OperatorPort for OldPort {
    fn snapshot(&mut self) -> Result<OperatorSnapshot, String> {
        Err("not requested".into())
    }
    fn execute(&mut self, _: OperatorCommand) -> Result<OperatorSnapshot, String> {
        Err("not requested".into())
    }
}
#[test]
fn existing_operator_ports_keep_explicit_unsupported_default() {
    assert!(
        OldPort
            .observation_controls()
            .unwrap_err()
            .contains("unsupported")
    );
}
