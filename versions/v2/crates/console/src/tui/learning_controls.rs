//! Page routing and typed edits only. The headless service owns Settings.
use super::*;
use crossterm::event::{KeyEvent, KeyModifiers};
use v2_analysis_contracts::operator_adaptive::*;
impl App {
    pub(super) fn handle_learning_key(&mut self, key: KeyEvent) -> bool {
        if self.selected_panel != 2
            || key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return false;
        }
        if key.code == KeyCode::F(11) {
            self.book.learning_visible = !self.book.learning_visible;
            self.book.visible = false;
            self.refresh_book();
            return true;
        }
        if !self.book.learning_visible {
            return false;
        }
        let edit = match key.code {
            KeyCode::Char('e') => AdaptiveEdit::Toggle,
            KeyCode::Char('c') => AdaptiveEdit::Cadence,
            KeyCode::Char('r') => AdaptiveEdit::Retention,
            KeyCode::Char('n') => AdaptiveEdit::Pairs,
            _ => return false,
        };
        self.book.requested_at = std::time::Instant::now();
        self.book.view = encode_adaptive_edit(edit)
            .and_then(|wire| super::book_controls::request_analysis(&self.client, &wire));
        self.status = match &self.book.view {
            Ok(_) => "Adaptive policy staged; a applies while CLOSED".into(),
            Err(e) => format!("Adaptive edit rejected: {e}"),
        };
        true
    }
}
