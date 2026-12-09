use super::*;
use v2_analysis_contracts::InputReason;
#[test]
fn attachment_ui_receives_both_sections_once_and_preserves_settings_lifecycle_keys() {
    assert_eq!(crate::operator_control::panel_name(5), "Analysis");
    let c = BookControls::default();
    assert_eq!(c.page, 5, "Analysis starts on thesis/opportunity");
    let mut app = App::from_initial_reply(UnixOperatorClient::new(), Err("offline fixture".into()));
    app.selected_panel = 5;
    assert!(app.handle_book_key(KeyEvent::new(KeyCode::Char(']'), KeyModifiers::NONE)));
    assert_eq!(app.book.page, 6);
    assert!(app.handle_book_key(KeyEvent::new(KeyCode::Char(']'), KeyModifiers::NONE)));
    assert_eq!(app.book.page, 7, "learning page follows the assessment page");
    assert!(app.handle_book_key(KeyEvent::new(KeyCode::Char(']'), KeyModifiers::NONE)));
    assert_eq!(app.book.page, 0);
    assert!(app.handle_book_key(KeyEvent::new(KeyCode::Char('['), KeyModifiers::NONE)));
    assert_eq!(app.book.page, 7);
    app.selected_panel = 2;
    app.book.visible = true;
    for key in [
        KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL),
        KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE),
        KeyEvent::new(KeyCode::Char('o'), KeyModifiers::NONE),
    ] {
        assert!(!app.handle_book_key(key));
    }
    let mut v = BookView::empty("DISABLED", "fixture");
    v.assessed_at_us = 1;
    let f = AnalysisEnvelope {
        schema_version: 1,
        measurement_schema_version: INTERNAL_MEASUREMENT_SCHEMA_VERSION,
        assessed_at_us: 1,
        settings_revision: None,
        settings_fingerprint: None,
        sections: AnalysisSections {
            book: Some(v),
            assessment: Some(AnalysisAssessmentView::unavailable(
                "DISABLED",
                InputReason::NotAdmitted,
                0,
                0,
            )),
        },
    };
    let wire = encode_analysis(&f).unwrap();
    let received = decode_reply(&wire).unwrap();
    assert_eq!(received, f);
    assert!(received.sections.book.is_some());
    assert!(received.sections.assessment.is_some());
}

#[test]
fn attachment_ui_actual_workspace_shows_disabled_and_open_settings_lock() {
    use ratatui::{Terminal, backend::TestBackend};
    let snapshot = offline_snapshot("fixture".into());
    let mut app = App::from_initial_reply(UnixOperatorClient::new(), Ok(snapshot));
    let mut book = BookView::empty("DISABLED", "not enabled");
    book.session_open = app.snapshot.session == SessionState::Open;
    app.book.view = Ok(AnalysisEnvelope {
        schema_version: 1,
        measurement_schema_version: INTERNAL_MEASUREMENT_SCHEMA_VERSION,
        assessed_at_us: 0,
        settings_revision: None,
        settings_fingerprint: None,
        sections: AnalysisSections {
            book: Some(book),
            assessment: Some(AnalysisAssessmentView::unavailable(
                "DISABLED",
                InputReason::NotAdmitted,
                0,
                0,
            )),
        },
    });
    app.selected_panel = 5;
    let mut t = Terminal::new(TestBackend::new(150, 40)).unwrap();
    t.draw(|f| super::super::draw(f, &app)).unwrap();
    let text = t
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect::<String>();
    assert!(text.contains("Terminal range"));
    assert!(text.contains("DISABLED"));
    assert!(text.contains("F10"));
    app.selected_panel = 2;
    app.book.visible = true;
    app.snapshot.session = SessionState::Open;
    app.book
        .view
        .as_mut()
        .unwrap()
        .sections
        .book
        .as_mut()
        .unwrap()
        .session_open = true;
    t.draw(|f| super::super::draw(f, &app)).unwrap();
    let text = t
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect::<String>();
    assert!(text.contains("OPEN / LOCKED"));
}
