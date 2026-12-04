//! One analytical request over the EXISTING operator connection machinery.
use super::*;
use crossterm::event::{KeyEvent, KeyModifiers};
use std::time::Instant;
use v2_analysis_contracts::{analysis_channel::*, operator_book::*};
pub(super) struct BookControls {
    pub visible: bool,
    pub learning_visible: bool,
    pub page: usize,
    pub view: Result<AnalysisEnvelope, String>,
    pub requested_at: Instant,
}
impl Default for BookControls {
    fn default() -> Self {
        Self {
            visible: false,
            learning_visible: false,
            page: 5,
            view: Err("not queried".into()),
            requested_at: Instant::now(),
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
        if self.selected_panel == 5
            || (self.selected_panel == 2 && (self.book.visible || self.book.learning_visible))
        {
            self.book.requested_at = Instant::now();
            self.book.view = request_analysis(&self.client, "ANALYSIS");
        }
    }
    pub(super) fn handle_book_key(&mut self, key: KeyEvent) -> bool {
        if self.selected_panel == 5 && matches!(key.code, KeyCode::Char('[' | ']')) {
            self.book.page =
                (self.book.page + if key.code == KeyCode::Char(']') { 1 } else { 7 }) % 8;
            return true;
        }
        match classify(self.selected_panel, key, self.book.visible) {
            Some(BookAction::Toggle) => {
                self.book.learning_visible = false;
                self.book.visible = !self.book.visible;
                self.refresh_book();
                true
            }
            Some(BookAction::Edit(edit)) => {
                self.book.requested_at = Instant::now();
                self.book.view =
                    encode_book_edit(edit).and_then(|c| request_analysis(&self.client, &c));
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
                    self.book.learning_visible = false;
                }
                false
            }
        }
    }
    pub(super) fn draw_book(&self, frame: &mut Frame, area: Rect, settings: bool) {
        let error = |frame: &mut Frame, message: &str| {
            if !settings && self.book.page >= 5 {
                crate::analysis_view::draw(frame, area, None, Some(message), self.book.page == 6);
            } else {
                crate::book_view::draw(frame, area, &Err(message.into()), settings, self.book.page);
            }
        };
        let reply = match &self.book.view {
            Ok(v) => v,
            Err(e) => return error(frame, e),
        };
        let Some(book) = &reply.sections.book else {
            return error(frame, "Book section not supplied");
        };
        if book.applied_revision != self.snapshot.applied_revision
            || book.applied_fingerprint != self.snapshot.applied_fingerprint
            || book.session_open != (self.snapshot.session == SessionState::Open)
        {
            return error(frame, "Runtime/session identity changed; refresh pending");
        }
        if self.book.learning_visible && settings {
            return crate::learning_view::draw(
                frame,
                area,
                reply
                    .sections
                    .assessment
                    .as_ref()
                    .and_then(|a| a.metrics.as_ref())
                    .and_then(|m| m.learning.as_ref()),
                settings,
            );
        }
        if settings || self.book.page < 5 {
            return crate::book_view::draw_snapshot(frame, area, book, settings, self.book.page);
        }
        if self.receipt.failure().is_some() {
            return error(frame, "Runtime snapshot unavailable; refresh pending");
        }
        if let Some(v) = &reply.sections.assessment {
            let context = crate::analysis_display::DisplayContext {
                applied_revision: self.snapshot.applied_revision,
                applied_fingerprint: self.snapshot.applied_fingerprint,
                source_generation: self.snapshot.market_source_generation,
                response_assessed_at_us: reply.assessed_at_us,
                request_age_us: self
                    .book
                    .requested_at
                    .elapsed()
                    .as_micros()
                    .try_into()
                    .unwrap_or(u64::MAX),
            };
            if let Err(reason) = crate::analysis_display::display_guard(
                v,
                reply.settings_revision,
                reply.settings_fingerprint,
                &context,
            ) {
                return error(frame, reason);
            }
        }
        if self.book.page == 7 {
            return crate::learning_view::draw(
                frame,
                area,
                reply
                    .sections
                    .assessment
                    .as_ref()
                    .and_then(|a| a.metrics.as_ref())
                    .and_then(|m| m.learning.as_ref()),
                false,
            );
        }
        crate::analysis_view::draw(
            frame,
            area,
            reply.sections.assessment.as_ref(),
            None,
            self.book.page == 6,
        );
    }
}
pub(super) fn request_analysis(
    client: &UnixOperatorClient,
    command: &str,
) -> Result<AnalysisEnvelope, String> {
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
    let view = decode_reply(&wire)?;
    super::exchange::remaining(deadline, std::time::Instant::now())?;
    Ok(view)
}
#[cfg(test)]
#[path = "analysis_attachment_spec.rs"]
mod attachment_spec;
#[cfg(test)]
#[path = "book_controls_spec.rs"]
mod spec;

fn decode_reply(wire: &str) -> Result<AnalysisEnvelope, String> {
    decode_analysis(wire.trim())
}
// Compile-only adapter for previously accepted book-only transport proof bodies.
#[cfg(test)]
fn request(client: &UnixOperatorClient, command: &str) -> Result<BookView, String> {
    request_analysis(client, command)?
        .sections
        .book
        .ok_or_else(|| "book section unavailable".into())
}
