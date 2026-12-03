//! One analytical request over the EXISTING operator connection machinery.
use super::*;
use crossterm::event::{KeyEvent, KeyModifiers};
use v2_analysis_contracts::operator_book::*;
pub(super) struct BookControls {
    pub visible: bool,
    pub page: usize,
    pub view: Result<BookView, String>,
}
impl Default for BookControls {
    fn default() -> Self {
        Self {
            visible: false,
            page: 0,
            view: Err("not queried".into()),
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BookAction {
    Toggle,
    Edit(BookEdit),
}
fn classify(panel: usize, key: KeyEvent, visible: bool) -> Option<BookAction> {
    if panel != 2
        || key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
    {
        return None;
    }
    if key.code == KeyCode::F(10) {
        return Some(BookAction::Toggle);
    }
    if !visible {
        return None;
    }
    let edit = match key.code {
        KeyCode::Char('e') => BookEdit::Toggle,
        KeyCode::Char('w') => BookEdit::Bands,
        KeyCode::Char('c') => BookEdit::Cadence,
        KeyCode::Char('r') => BookEdit::Concentration,
        KeyCode::Char('z') => BookEdit::Coverage,
        KeyCode::Char('n') => BookEdit::Depletion,
        KeyCode::Char('R') => BookEdit::Recovery,
        _ => return None,
    };
    Some(BookAction::Edit(edit))
}
impl App {
    pub(super) fn refresh_book(&mut self) {
        if self.selected_panel == 5 || (self.selected_panel == 2 && self.book.visible) {
            self.book.view = request(&self.client, "ANALYSIS");
        }
    }
    pub(super) fn handle_book_key(&mut self, key: KeyEvent) -> bool {
        if self.selected_panel == 5 && matches!(key.code, KeyCode::Char('[' | ']')) {
            self.book.page =
                (self.book.page + if key.code == KeyCode::Char(']') { 1 } else { 4 }) % 5;
            return true;
        }
        match classify(self.selected_panel, key, self.book.visible) {
            Some(BookAction::Toggle) => {
                self.book.visible = !self.book.visible;
                self.refresh_book();
                true
            }
            Some(BookAction::Edit(edit)) => {
                self.book.view = encode_book_edit(edit).and_then(|c| request(&self.client, &c));
                self.status = match &self.book.view {
                    Ok(_) => "Book candidate staged; a applies while CLOSED".into(),
                    Err(e) => format!("Book edit rejected: {e}"),
                };
                true
            }
            None => {
                if self.selected_panel == 2
                    && matches!(key.code, KeyCode::Char('s') | KeyCode::F(2..=9))
                {
                    self.book.visible = false;
                }
                false
            }
        }
    }
    pub(super) fn draw_book(&self, frame: &mut Frame, area: Rect, settings: bool) {
        if let Ok(v) = &self.book.view {
            if v.applied_revision != self.snapshot.applied_revision
                || v.applied_fingerprint != self.snapshot.applied_fingerprint
                || v.session_open != (self.snapshot.session == SessionState::Open)
            {
                return crate::book_view::draw(
                    frame,
                    area,
                    &Err("refreshing: runtime/session identity changed".into()),
                    settings,
                    self.book.page,
                );
            }
        }
        crate::book_view::draw(frame, area, &self.book.view, settings, self.book.page);
    }
}
fn request(client: &UnixOperatorClient, command: &str) -> Result<BookView, String> {
    let deadline = std::time::Instant::now() + Duration::from_millis(100);
    let mut io =
        super::mio_connection::MioConnection::connect(&client.socket).map_err(|e| e.to_string())?;
    let wire = super::exchange::drive(
        &mut io,
        format!("{command}\n").as_bytes(),
        BOOK_WIRE_MAX_BYTES,
        deadline,
        std::time::Instant::now,
    )?;
    if let Some(e) = wire.strip_prefix("ERROR|") {
        return Err(e.into());
    }
    let view = decode_book_view(&wire)?;
    super::exchange::remaining(deadline, std::time::Instant::now())?;
    Ok(view)
}
#[cfg(test)]
#[path = "book_controls_spec.rs"]
mod spec;
