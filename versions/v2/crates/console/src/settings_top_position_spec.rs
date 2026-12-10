use crate::operator_control::{ControlResolution, classify_key, wire_command};
use crate::settings_top_position_view::draw_settings_top_position_workspace;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{Terminal, backend::TestBackend, style::Color};
use v2_runtime_core::{
    OperatorCommand, SessionState, TopPositionPolicyEdit as Edit,
    TopPositionRuntimePolicy as Policy,
};
use v2_runtime_core::{OperatorSnapshot, TopPositionPolicyView};
fn policy() -> TopPositionPolicyView {
    TopPositionPolicyView {
        schema_version: 1,
        assessed_at_us: 5,
        session: SessionState::Closed,
        runtime_supported: true,
        capture_enabled: true,
        staged_enabled: true,
        staged_poll_us: 300_000_000,
        staged_max_age_us: 600_000_000,
        applied_schema_version: Some(9),
        applied_revision: Some(7),
        applied_fingerprint: Some(11),
        applied_enabled: Some(false),
        applied_poll_us: Some(300_000_000),
        applied_max_age_us: Some(600_000_000),
        period_us: 300_000_000,
        runtime_policy: Policy::Disabled,
    }
}
fn base() -> OperatorSnapshot {
    let mut s = super::super::offline_snapshot("test".into());
    s.applied_revision = Some(7);
    s.applied_fingerprint = Some(11);
    s
}
fn render(
    width: u16,
    height: u16,
    view: Result<TopPositionPolicyView, String>,
) -> ratatui::buffer::Buffer {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|f| {
            draw_settings_top_position_workspace(
                f,
                f.area(),
                &base(),
                &Err("F1 not requested".into()),
                &Err("F2 not requested".into()),
                &view,
            )
        })
        .unwrap();
    terminal.backend().buffer().clone()
}
fn text(buffer: &ratatui::buffer::Buffer) -> String {
    buffer.content.iter().map(|c| c.symbol()).collect()
}
#[test]
fn policy_keys_are_settings_only_and_existing_ctrl_p_is_preserved() {
    for (key, edit, token) in [
        ('v', Edit::Toggle, "TOP_POSITION_TOGGLE"),
        ('V', Edit::CyclePoll, "TOP_POSITION_POLL_NEXT"),
        ('Y', Edit::CycleMaxAge, "TOP_POSITION_AGE_NEXT"),
    ] {
        let cmd = OperatorCommand::EditTopPositionPolicy(edit);
        assert_eq!(
            classify_key(2, KeyEvent::new(KeyCode::Char(key), KeyModifiers::NONE)),
            Some(ControlResolution::Dispatch(cmd))
        );
        assert!(matches!(
            classify_key(1, KeyEvent::new(KeyCode::Char(key), KeyModifiers::NONE)),
            Some(ControlResolution::Denied(_))
        ));
        assert_eq!(wire_command(cmd), token);
    }
    assert_eq!(
        classify_key(2, KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL)),
        Some(ControlResolution::Dispatch(
            OperatorCommand::ToggleMarketData
        ))
    );
}
#[test]
fn policy_columns_align_and_selected_on_applied_off_have_distinct_colors() {
    let b = render(140, 48, Ok(policy()));
    let s = text(&b);
    assert!(s.contains("Top trader positions"));
    assert!(s.contains("SELECTED"));
    let rows: Vec<String> = b
        .content
        .chunks(140)
        .map(|row| row.iter().map(|c| c.symbol()).collect())
        .collect();
    let header = rows
        .iter()
        .find(|s| s.contains("SELECTED") && s.contains("RUNTIME"))
        .unwrap();
    let enabled = rows
        .iter()
        .find(|s| s.contains("Sampler") && s.contains("OFF"))
        .unwrap();
    assert_eq!(header.find("SELECTED"), enabled.find("ON"));
    assert_eq!(header.find("RUNTIME"), enabled.find("OFF"));
    assert!(
        b.content
            .iter()
            .any(|c| c.symbol() == "O" && c.fg == Color::Green)
    );
    assert!(
        b.content
            .iter()
            .any(|c| c.symbol() == "O" && c.fg == Color::Red)
    );
    assert!(s.contains("hash 11"));
    assert!(s.contains("CLOSED"));
}
#[test]
fn compact_and_wide_show_policy_units_identity_and_configuration_not_live_claims() {
    for (w, h) in [(140, 48), (70, 30)] {
        let s = text(&render(w, h, Ok(policy())));
        for needed in [
            "Top trader positions",
            "300.00s",
            "600.00s",
            "hash 11",
            "CLOSED",
        ] {
            assert!(s.contains(needed), "missing {needed} at {w}x{h}");
        }
        assert!(!s.contains("SOURCE HEALTHY"));
    }
}
#[test]
fn errors_and_identity_mismatch_are_explicit_without_mixing_applied_state() {
    let s = text(&render(140, 48, Err("read delayed".into())));
    assert!(s.contains("F3 unavailable"));
    assert!(s.contains("read delayed"));
    let mut v = policy();
    v.applied_fingerprint = Some(22);
    let s = text(&render(140, 48, Ok(v)));
    assert!(s.contains("refreshing"));
    assert!(!s.contains("hash 22"));
}
#[test]
fn transport_accepts_only_one_bounded_complete_policy_frame() {
    let v = policy();
    let wire = v2_runtime_core::encode_top_position_policy(&v).unwrap() + "\n";
    assert_eq!(super::read_reply(std::io::Cursor::new(wire)).unwrap(), v);
    for bad in [
        "x".repeat(514),
        "PP2|1\n".into(),
        "PP1|1".into(),
        "ERROR|unsupported policy\n".into(),
    ] {
        assert!(super::read_reply(std::io::Cursor::new(bad)).is_err());
    }
}

#[test]
fn expired_shared_refresh_allowance_refuses_before_connecting() {
    let client = super::super::UnixOperatorClient {
        socket: std::path::PathBuf::from("/not-used-expired-f3-budget"),
    };
    let elapsed = std::time::Instant::now() - std::time::Duration::from_millis(1);
    assert!(
        super::request(&client, elapsed)
            .unwrap_err()
            .contains("deadline")
    );
    assert!(
        super::super::positioning_policy::request_at(&client, elapsed)
            .unwrap_err()
            .contains("deadline")
    );
}
