use super::*;
use crate::operator_control::{ControlResolution, classify_key, wire_command};
use v2_runtime_core::{ObservationSwitch, OperatorCommand};
#[test]
fn required_function_keys_stage_each_named_flag_only_in_settings() {
    let tokens = [
        "OBS_TRADES_TOGGLE",
        "OBS_RPI_TOGGLE",
        "OBS_REFERENCE_TOGGLE",
        "OBS_OI_TOGGLE",
        "OBS_LIQUIDATIONS_TOGGLE",
        "OBS_HISTORY_TOGGLE",
        "OBS_DISPLAY_TOGGLE",
    ];
    for (i, (edit, token)) in ObservationSwitch::ALL.into_iter().zip(tokens).enumerate() {
        let key = KeyEvent::new(KeyCode::F(i as u8 + 2), KeyModifiers::NONE);
        let cmd = OperatorCommand::ToggleObservationSource(edit);
        assert_eq!(classify_key(2, key), Some(ControlResolution::Dispatch(cmd)));
        assert_eq!(wire_command(cmd), token);
        for panel in [0, 1, 3, 4] {
            assert!(matches!(
                classify_key(panel, key),
                Some(ControlResolution::Denied(_))
            ));
        }
    }
}
#[test]
fn page_navigation_is_settings_only_and_never_changes_domain_values() {
    let mut page = SourceControls::default();
    let key = KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE);
    assert!(!page.toggle_page(0, key));
    assert!(!page.visible);
    assert!(page.toggle_page(2, key));
    assert!(page.visible);
    assert!(page.toggle_page(2, key));
    assert!(!page.visible);
    assert!(!page.toggle_page(2, KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL)));
    assert!(!page.toggle_page(1, KeyEvent::new(KeyCode::F(2), KeyModifiers::NONE)));
    assert!(!page.visible);
    assert!(!page.toggle_page(2, KeyEvent::new(KeyCode::F(2), KeyModifiers::NONE)));
    assert!(page.visible); // Dispatch continues to the backend, never a local edit.
}

#[test]
fn positioning_page_toggle_is_settings_only_and_keeps_sources_exclusive() {
    let mut page = SourceControls::default();
    let positioning = KeyEvent::new(KeyCode::F(9), KeyModifiers::NONE);
    for panel in [0, 1, 3, 4] {
        assert!(!page.toggle_page(panel, positioning));
    }
    assert!(page.toggle_page(2, positioning));
    assert!(!page.visible);
    assert!(page.toggle_page(2, KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE)));
    assert!(page.visible);
    assert!(page.toggle_page(2, positioning));
    assert!(!page.visible);
    assert!(page.toggle_page(2, positioning));
    assert!(!page.visible);
}
#[test]
fn source_decode_rejects_late_results_and_preserves_explicit_backend_error() {
    let now = Instant::now();
    let deadline = now + Duration::from_millis(100);
    assert_eq!(
        decode_at("ERROR|source controls delayed", deadline, || now).unwrap_err(),
        "source controls delayed"
    );
    let wire = "OC1|1|42|C|1|0|1000000|7|20|30|0000000";
    assert!(decode_observation_controls(wire).is_ok());
    let mut clocks = [now, deadline + Duration::from_micros(1)].into_iter();
    assert!(
        decode_at(wire, deadline, || clocks.next().unwrap())
            .unwrap_err()
            .contains("deadline")
    );
}
