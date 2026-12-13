use super::super::{draw, offline_snapshot, receipt::ReadReceipt, Focus};
use super::*;
use crate::operator_control::{classify_key, ControlResolution};
use ratatui::{backend::TestBackend, Terminal};
use v2_runtime_core::{
    GlobalAccountPolicyView, GlobalAccountRuntimePolicy, SessionState, TopAccountPolicyView,
    TopAccountRuntimePolicy, TopPositionPolicyView, TopPositionRuntimePolicy,
};

macro_rules! policy {
    ($view:ident, $state:expr) => {
        $view {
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
            runtime_policy: $state,
        }
    };
}

fn app(valid_policies: bool) -> App {
    let mut snapshot = offline_snapshot("render fixture".into());
    snapshot.settings_state = "SAVED".into();
    snapshot.settings_sync_state = "PENDING APPLY".into();
    snapshot.revision = Some(8);
    snapshot.fingerprint = Some(12);
    snapshot.applied_revision = Some(7);
    snapshot.applied_fingerprint = Some(11);
    snapshot.leverage = 5.0;
    snapshot.applied_leverage = 3.0;
    snapshot.recorder_reason = "OFF by applied Settings".into();
    App {
        #[cfg(feature = "roadmap-6-analysis")]
        book: crate::tui::book_controls::BookControls::default(),
        client: UnixOperatorClient::new(),
        receipt: ReadReceipt::received(),
        decision: crate::tui::decision_controls::DecisionControls::at(None),
        source_controls: SourceControls::default(),
        snapshot,
        policy: if valid_policies {
            Ok(policy!(
                GlobalAccountPolicyView,
                GlobalAccountRuntimePolicy::Disabled
            ))
        } else {
            Err("not queried".into())
        },
        top_account_policy: if valid_policies {
            Ok(policy!(
                TopAccountPolicyView,
                TopAccountRuntimePolicy::Disabled
            ))
        } else {
            Err("not queried".into())
        },
        top_position_policy: if valid_policies {
            Ok(policy!(
                TopPositionPolicyView,
                TopPositionRuntimePolicy::Disabled
            ))
        } else {
            Err("not queried".into())
        },
        focus: Focus::Main,
        selected_panel: 2,
        status: "render fixture".into(),
        quit: false,
    }
}

fn render(app: &App, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| draw(frame, app)).unwrap();
    terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect()
}

#[test]
fn general_preserves_core_settings_with_valid_or_unavailable_policy_views() {
    for valid in [false, true] {
        let app = app(valid);
        for (width, height) in [(180, 48), (160, 44), (90, 30), (78, 27)] {
            let text = render(&app, width, height);
            for required in [
                "PENDING APPLY",
                "OFF by applied Settings",
                "m memory-only",
                "F9 positioning",
            ] {
                assert!(
                    text.contains(required),
                    "missing {required} at {width}x{height}, valid={valid}"
                );
            }
            assert!(!text.contains("F3 policy"));
            if width >= 160 {
                for required in [
                    "Lifecycle & identity",
                    "Operation & context",
                    "3.0x",
                    "SELECTED",
                    "RUNTIME",
                ] {
                    assert!(
                        text.contains(required),
                        "missing {required} at {width}x{height}"
                    );
                }
            }
        }
    }
}

#[test]
fn positioning_and_sources_pages_have_explicit_back_navigation() {
    let mut app = app(false);
    assert!(app
        .source_controls
        .toggle_page(2, KeyEvent::new(KeyCode::F(9), KeyModifiers::NONE)));
    assert!(app.source_controls.positioning_visible);
    assert!(!app.source_controls.visible);
    for (width, height) in [(180, 48), (78, 27)] {
        let text = render(&app, width, height);
        assert!(text.contains("F3 unavailable"));
        assert!(text.contains("F9 settings"));
    }
    assert!(app
        .source_controls
        .toggle_page(2, KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE)));
    assert!(!app.source_controls.positioning_visible);
    assert!(app.source_controls.visible);
    assert!(render(&app, 90, 30).contains("Sources unavailable"));
    assert!(app
        .source_controls
        .toggle_page(2, KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE)));
    assert!(!app.source_controls.positioning_visible && !app.source_controls.visible);
}

#[test]
fn policy_keys_focus_details_without_consuming_backend_dispatch() {
    for code in ['g', 'J', 'K', 'u', 'U', 'I', 'v', 'V', 'Y'] {
        let key = KeyEvent::new(KeyCode::Char(code), KeyModifiers::NONE);
        let mut page = SourceControls {
            visible: true,
            ..SourceControls::default()
        };
        assert!(!page.toggle_page(2, key));
        assert!(page.positioning_visible && !page.visible);
        assert!(matches!(
            classify_key(2, key),
            Some(ControlResolution::Dispatch(_))
        ));
        for panel in [0, 1, 3, 4] {
            let mut page = SourceControls::default();
            assert!(!page.toggle_page(panel, key));
            assert!(!page.positioning_visible && !page.visible);
        }
        for modifier in [KeyModifiers::CONTROL, KeyModifiers::ALT] {
            let mut page = SourceControls::default();
            assert!(!page.toggle_page(2, KeyEvent::new(key.code, modifier)));
            assert!(!page.positioning_visible);
        }
    }
    for function in 2..=8 {
        let mut page = SourceControls {
            positioning_visible: true,
            ..SourceControls::default()
        };
        assert!(!page.toggle_page(2, KeyEvent::new(KeyCode::F(function), KeyModifiers::NONE)));
        assert!(page.visible && !page.positioning_visible);
    }
}
