use super::*;
use ratatui::{Terminal, backend::TestBackend, buffer::Buffer};
fn view() -> ObservationControlsView {
    ObservationControlsView {
        schema_version: 1,
        assessed_at_us: 42,
        session: SessionState::Closed,
        runtime_supported: true,
        capture_enabled: false,
        staged_enabled: [true; 7],
        applied_schema_version: Some(7),
        applied_revision: Some(20),
        applied_fingerprint: Some(30),
        applied_enabled: Some([false; 7]),
    }
}
fn base() -> OperatorSnapshot {
    let mut b = super::super::offline_snapshot("runtime alive".into());
    b.applied_revision = Some(20);
    b.applied_fingerprint = Some(30);
    b
}
fn render(width: u16, height: u16, reply: Result<ObservationControlsView, String>) -> Buffer {
    let mut t = Terminal::new(TestBackend::new(width, height)).unwrap();
    t.draw(|f| draw(f, f.area(), &base(), &reply)).unwrap();
    t.backend().buffer().clone()
}
fn text(b: &Buffer) -> String {
    b.content.iter().map(|c| c.symbol()).collect()
}
#[test]
fn all_rows_and_selected_applied_columns_align_with_explicit_configuration_colors() {
    for width in [70, 140] {
        let b = render(width, 24, Ok(view()));
        let s = text(&b);
        for label in [
            "Executed trades",
            "RPI depth L1000",
            "Reference prices",
            "Current OI",
            "Liquidations",
            "Historical OI",
            "Observation view",
            "hash 30",
            "CONFIGURATION ONLY",
        ] {
            assert!(s.contains(label), "missing{label}");
        }
        let rows: Vec<String> = b
            .content
            .chunks(width as usize)
            .map(|r| r.iter().map(|c| c.symbol()).collect())
            .collect();
        let header = rows.iter().find(|r| r.contains("SELECTED")).unwrap();
        for row in rows
            .iter()
            .filter(|r| r.contains("ON") && r.contains("OFF"))
        {
            assert_eq!(header.find("SELECTED"), row.find("ON"));
            assert_eq!(header.find("RUNTIME"), row.find("OFF"));
        }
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
        assert!(s.contains("dataset-only"));
        assert!(!s.contains("SOURCE HEALTHY"));
    }
}
#[test]
fn unavailable_mismatched_unapplied_and_unsupported_states_are_explicit() {
    assert!(
        text(&render(90, 24, Err("socket unavailable".into()))).contains("Sources unavailable")
    );
    let mut v = view();
    v.applied_fingerprint = Some(999);
    let s = text(&render(90, 24, Ok(v)));
    assert!(s.contains("refreshing"));
    assert!(!s.contains("Executed trades"));
    let mut v = view();
    v.runtime_supported = false;
    assert!(text(&render(90, 24, Ok(v))).contains("UNSUPPORTED BUILD"));
    let mut v = view();
    v.applied_revision = None;
    v.applied_fingerprint = None;
    v.applied_enabled = None;
    v.applied_schema_version = None;
    let mut b = base();
    b.applied_revision = None;
    b.applied_fingerprint = None;
    let mut t = Terminal::new(TestBackend::new(90, 24)).unwrap();
    t.draw(|f| draw(f, f.area(), &b, &Ok(v))).unwrap();
    assert!(text(t.backend().buffer()).contains("UNCONFIGURED"));
}
#[test]
fn full_app_keeps_last_snapshot_warning_while_sources_page_is_visible() {
    let mut app =
        super::super::App::from_initial_reply(super::super::UnixOperatorClient::new(), Ok(base()));
    app.selected_panel = 2;
    app.source_controls.visible = true;
    app.source_controls.view = Ok(view());
    app.receive_snapshot(Err("operator unavailable".into()), false);
    let mut t = Terminal::new(TestBackend::new(160, 40)).unwrap();
    t.draw(|f| super::super::draw(f, &app)).unwrap();
    let s = text(t.backend().buffer());
    assert!(s.contains("LAST SNAPSHOT"));
    assert!(s.contains("OPERATOR READ UNAVAILABLE"));
    assert!(s.contains("Executed trades"));
    assert!(!s.contains("LIVE PUBLIC"));
}
#[test]
fn locked_and_small_views_never_fabricate_ready_source_state() {
    let mut v = view();
    v.session = SessionState::Open;
    let mut b = base();
    b.session = SessionState::Open;
    let mut t = Terminal::new(TestBackend::new(90, 24)).unwrap();
    t.draw(|f| draw(f, f.area(), &b, &Ok(v))).unwrap();
    assert!(text(t.backend().buffer()).contains("OPEN / LOCKED"));
    assert!(text(&render(30, 12, Ok(view()))).contains("needs35columns"));
}

#[test]
fn minimum_supported_layout_retains_partial_and_dataset_only_labels() {
    let s = text(&render(35, 15, Ok(view())));
    assert!(s.contains("Partial liqs"));
    assert!(s.contains("OI datasets"));
    assert!(s.contains("F8"));
}
