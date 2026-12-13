use crate::operator_control::{classify_key, wire_command, ControlResolution};
use crate::settings_policy_view::draw_settings_policy_workspace;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, style::Color, Terminal};
use v2_runtime_core::{
    GlobalAccountPolicyEdit as Edit, GlobalAccountRuntimePolicy as Policy, OperatorCommand,
    SessionState,
};
use v2_runtime_core::{GlobalAccountPolicyView, OperatorSnapshot};
fn policy() -> GlobalAccountPolicyView {
    GlobalAccountPolicyView {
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
    view: Result<GlobalAccountPolicyView, String>,
) -> ratatui::buffer::Buffer {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|f| draw_settings_policy_workspace(f, f.area(), &base(), &view))
        .unwrap();
    terminal.backend().buffer().clone()
}
fn text(buffer: &ratatui::buffer::Buffer) -> String {
    buffer.content.iter().map(|c| c.symbol()).collect()
}
#[test]
fn policy_keys_are_settings_only_and_existing_ctrl_p_is_preserved() {
    for (key, edit, token) in [
        ('g', Edit::Toggle, "GLOBAL_ACCOUNT_TOGGLE"),
        ('J', Edit::CyclePoll, "GLOBAL_ACCOUNT_POLL_NEXT"),
        ('K', Edit::CycleMaxAge, "GLOBAL_ACCOUNT_AGE_NEXT"),
    ] {
        let cmd = OperatorCommand::EditGlobalAccountPolicy(edit);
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
    assert!(s.contains("Global accounts"));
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
    assert!(b
        .content
        .iter()
        .any(|c| c.symbol() == "O" && c.fg == Color::Green));
    assert!(b
        .content
        .iter()
        .any(|c| c.symbol() == "O" && c.fg == Color::Red));
    assert!(s.contains("hash 11"));
    assert!(s.contains("CLOSED"));
}
#[test]
fn compact_and_wide_show_policy_units_identity_and_configuration_not_live_claims() {
    for (w, h) in [(140, 48), (70, 30)] {
        let s = text(&render(w, h, Ok(policy())));
        for needed in ["Global accounts", "300.00s", "600.00s", "hash 11", "CLOSED"] {
            assert!(s.contains(needed), "missing {needed} at {w}x{h}");
        }
        assert!(!s.contains("SOURCE HEALTHY"));
    }
}
#[test]
fn errors_and_identity_mismatch_are_explicit_without_mixing_applied_state() {
    let s = text(&render(140, 48, Err("read delayed".into())));
    assert!(s.contains("F1 unavailable"));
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
    let wire = v2_runtime_core::encode_global_account_policy(&v).unwrap() + "\n";
    assert_eq!(super::read_reply(std::io::Cursor::new(wire)).unwrap(), v);
    for bad in [
        "x".repeat(514),
        "PS2|1\n".into(),
        "PS1|1".into(),
        "ERROR|unsupported policy\n".into(),
    ] {
        assert!(super::read_reply(std::io::Cursor::new(bad)).is_err());
    }
}

mod native {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        os::unix::net::UnixListener,
        time::{Duration, Instant},
    };
    struct Owned(std::path::PathBuf);
    impl Drop for Owned {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn exchange(
        root: &std::path::Path,
        name: &str,
        reply: Vec<u8>,
        trickle: bool,
    ) -> (Result<GlobalAccountPolicyView, String>, Duration) {
        let path = root.join(name);
        let listener = UnixListener::bind(&path).unwrap();
        listener.set_nonblocking(true).unwrap();
        let worker = std::thread::spawn(move || {
            let until = Instant::now() + Duration::from_secs(1);
            let mut stream = loop {
                match listener.accept() {
                    Ok((s, _)) => break s,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < until =>
                    {
                        std::thread::sleep(Duration::from_millis(1))
                    }
                    Err(e) => return Err(e.to_string()),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_millis(200)))
                .unwrap();
            stream
                .set_write_timeout(Some(Duration::from_millis(200)))
                .unwrap();
            let mut line = String::new();
            BufReader::new(stream.try_clone().unwrap())
                .read_line(&mut line)
                .unwrap();
            assert_eq!(line, "GLOBAL_ACCOUNT_POLICY\n");
            if trickle {
                for b in reply {
                    if stream.write_all(&[b]).is_err() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            } else {
                let _ = stream.write_all(&reply);
            }
            Ok(())
        });
        let client = super::super::super::UnixOperatorClient { socket: path };
        let begin = Instant::now();
        let result = super::super::request(&client);
        let elapsed = begin.elapsed();
        worker.join().unwrap().unwrap();
        (result, elapsed)
    }
    #[test]
    fn unix_policy_query_has_one_deadline_even_with_slow_progress_and_keeps_refresh_scoped() {
        let root = std::path::PathBuf::from(format!(
            "/tmp/v2ps-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_micros()
        ));
        std::fs::create_dir(&root).unwrap();
        let owned = Owned(root);
        let wire = v2_runtime_core::encode_global_account_policy(&policy()).unwrap() + "\n";
        assert_eq!(
            exchange(&owned.0, "valid", wire.into_bytes(), false)
                .0
                .unwrap(),
            policy()
        );
        for (name, reply) in [
            ("unsupported", b"ERROR|unsupported policy\n".to_vec()),
            ("oversize", vec![b'x'; 514]),
            ("bad", b"PS2|1\n".to_vec()),
        ] {
            assert!(exchange(&owned.0, name, reply, false).0.is_err());
        }
        let (result, elapsed) =
            exchange(&owned.0, "slow", b"PS1|1234567890123456789".to_vec(), true);
        assert!(
            elapsed < Duration::from_millis(220),
            "partial reads renewed total deadline: {elapsed:?}"
        );
        assert!(result.unwrap_err().contains("deadline"));
        let mut app = super::super::super::App {
            #[cfg(feature = "roadmap-6-analysis")]
            book: crate::tui::book_controls::BookControls::default(),
            client: super::super::super::UnixOperatorClient {
                socket: owned.0.join("absent"),
            },
            snapshot: base(),
            policy: Err("sentinel".into()),
            top_account_policy: Err("sentinel".into()),
            top_position_policy: Err("not queried".into()),
            focus: super::super::super::Focus::Main,
            selected_panel: 1,
            status: "stable".into(),
            receipt: super::super::super::receipt::ReadReceipt::received(),
            decision: crate::tui::decision_controls::DecisionControls::at(None),
            source_controls: super::super::super::source_controls::SourceControls::default(),
            quit: false,
        };
        let snapshot = app.snapshot.clone();
        app.refresh_policy();
        assert_eq!(app.policy, Err("sentinel".into()));
        app.selected_panel = 2;
        app.refresh_policy();
        assert!(app.policy.unwrap_err().contains("disconnected"));
        assert_eq!(app.snapshot, snapshot);
    }
}
