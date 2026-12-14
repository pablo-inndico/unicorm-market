use super::super::{draw, offline_snapshot, Focus, UnixOperatorClient};
use super::*;
use ratatui::{backend::TestBackend, Terminal};
fn app() -> App {
    App {
        #[cfg(feature = "roadmap-6-analysis")]
        book: crate::tui::book_controls::BookControls::default(),
        client: UnixOperatorClient::new(),
        receipt: ReadReceipt::received(),
        decision: crate::tui::decision_controls::DecisionControls::at(None),
        source_controls: super::super::source_controls::SourceControls::default(),
        snapshot: offline_snapshot("runtime alive; operator detached safely".into()),
        policy: Err("not queried".into()),
        top_account_policy: Err("not queried".into()),
        top_position_policy: Err("not queried".into()),
        focus: Focus::Main,
        selected_panel: 0,
        status: "ready".into(),
        quit: false,
    }
}
fn rendered(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(160, 40)).unwrap();
    terminal.draw(|f| draw(f, app)).unwrap();
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect()
}
#[test]
fn required_failed_receipt_marks_entire_retained_snapshot_cached() {
    let mut app = app();
    app.snapshot.market_source = "binance-public-futures".into();
    app.snapshot.market_events = 42;
    app.snapshot.market_state = "VALID".into();
    let before = v2_runtime_core::encode_operator_snapshot(&app.snapshot);
    app.receive_snapshot(Err("operator total deadline exceeded".into()), false);
    assert_eq!(
        v2_runtime_core::encode_operator_snapshot(&app.snapshot),
        before
    );
    let text = rendered(&app);
    assert!(text.contains("LAST SNAPSHOT"));
    assert!(text.contains("OPERATOR READ UNAVAILABLE"));
    assert!(text.contains("deadline exceeded"));
    assert!(!text.contains("LIVE PUBLIC"));
}
#[test]
fn new_valid_receipt_recovers_from_error_and_uses_new_identity() {
    let mut app = app();
    app.receive_snapshot(Err("offline".into()), false);
    let mut next = app.snapshot.clone();
    next.applied_revision = Some(99);
    next.status = "runtime alive; recovered".into();
    app.receive_snapshot(Ok(next), false);
    assert!(app.receipt.failure().is_none());
    assert_eq!(app.snapshot.applied_revision, Some(99));
    let text = rendered(&app);
    assert!(!text.contains("LAST SNAPSHOT"));
    assert!(text.contains("RUNTIME ATTACHED"));
}
#[test]
fn local_help_does_not_clear_failed_receipt() {
    let mut app = app();
    app.receive_snapshot(Err("socket unavailable".into()), false);
    app.handle_key(super::super::KeyCode::Char('?'));
    assert!(rendered(&app).contains("LAST SNAPSHOT"));
}
#[test]
fn first_missing_receipt_is_not_claimed_as_cached_market_data() {
    let mut app = app();
    app.receipt = ReadReceipt::missing();
    app.receive_snapshot(Err("no service".into()), false);
    let text = rendered(&app);
    assert!(text.contains("NO SNAPSHOT"));
    assert!(!text.contains("LAST SNAPSHOT"));
}
#[test]
fn command_response_failure_keeps_data_and_marks_outcome_unconfirmed() {
    let mut app = app();
    let before = v2_runtime_core::encode_operator_snapshot(&app.snapshot);
    app.receive_snapshot(Err("reply deadline exceeded".into()), true);
    assert_eq!(
        v2_runtime_core::encode_operator_snapshot(&app.snapshot),
        before
    );
    assert!(app.status.contains("outcome unconfirmed"));
    assert!(app.receipt.failure().is_some());
}
#[test]
fn receipt_reason_is_bounded_and_cannot_add_terminal_lines() {
    let mut r = ReadReceipt::received();
    r.failed(&format!("\n\u{1b}{}extra", "á".repeat(400)));
    assert_eq!(r.failure().unwrap().chars().count(), 256);
    assert!(r.failure().unwrap().chars().all(|c| !c.is_control()));
}

#[test]
fn initial_transport_error_cannot_make_synthetic_snapshot_look_attached() {
    let app = App::from_initial_reply(
        UnixOperatorClient::new(),
        Err("operator connection unavailable".into()),
    );
    assert!(!super::super::runtime_is_attached(&app.snapshot));
    assert_eq!(app.receipt.banner(), Some("NO SNAPSHOT"));
    let text = rendered(&app);
    assert!(!text.contains("RUNTIME ATTACHED"));
    assert!(text.contains("NO SNAPSHOT"));
}
