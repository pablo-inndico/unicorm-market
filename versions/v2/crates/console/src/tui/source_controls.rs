//! UI-local page/receipt state; backend remains the Settings authority.
use super::{App, KeyCode, UnixOperatorClient};
use crossterm::event::{KeyEvent, KeyModifiers};
use ratatui::{Frame, layout::Rect};
use std::time::{Duration, Instant};
use v2_runtime_core::{ObservationControlsView, OperatorPort, decode_observation_controls};

pub(super) struct SourceControls {
    pub(super) visible: bool,
    pub(super) positioning_visible: bool,
    pub(super) view: Result<ObservationControlsView, String>,
}
impl Default for SourceControls {
    fn default() -> Self {
        Self {
            visible: false,
            positioning_visible: false,
            view: Err("not queried".into()),
        }
    }
}
impl SourceControls {
    fn toggle_page(&mut self, panel: usize, key: KeyEvent) -> bool {
        let unmodified = !key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        if panel == 2 && unmodified {
            if key.code == KeyCode::F(9) {
                self.positioning_visible = !self.positioning_visible;
                self.visible = false;
                return true;
            }
            if matches!(
                key.code,
                KeyCode::Char('g' | 'J' | 'K' | 'u' | 'U' | 'I' | 'v' | 'V' | 'Y')
            ) {
                self.positioning_visible = true;
                self.visible = false;
                return false; // Preserve typed backend command dispatch.
            }
        }
        if panel == 2 && matches!(key.code, KeyCode::F(2..=8)) {
            self.visible = true;
            self.positioning_visible = false;
            return false; // Continue into typed command dispatch; do not edit Settings here.
        }
        if panel != 2
            || key.code != KeyCode::Char('s')
            || key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return false;
        }
        self.visible = !self.visible;
        self.positioning_visible = false;
        true
    }
}
impl App {
    pub(super) fn draw_settings_page(&self, frame: &mut Frame, area: Rect) {
        #[cfg(feature = "roadmap-6-analysis")]
        if self.book.visible || self.book.learning_visible {
            return self.draw_book(frame, area, true);
        }
        if self.source_controls.visible {
            super::source_controls_view::draw(
                frame,
                area,
                &self.snapshot,
                &self.source_controls.view,
            );
        } else if self.source_controls.positioning_visible {
            crate::settings_top_position_view::draw_settings_top_position_workspace(
                frame,
                area,
                &self.snapshot,
                &self.policy,
                &self.top_account_policy,
                &self.top_position_policy,
            );
        } else {
            crate::settings_view::draw_settings_workspace(frame, area, &self.snapshot);
        }
    }
    pub(super) fn handle_sources_key(&mut self, key: KeyEvent) -> bool {
        if !self.source_controls.toggle_page(self.selected_panel, key) {
            return false;
        }
        self.refresh_settings_controls();
        self.status = self.action_hint().into();
        true
    }
    pub(super) fn refresh_settings_controls(&mut self) {
        #[cfg(feature = "roadmap-6-analysis")]
        if self.selected_panel == 2 && (self.book.visible || self.book.learning_visible) {
            return;
        }
        if self.selected_panel == 2 && self.source_controls.visible {
            self.source_controls.view = self.client.observation_controls();
        } else {
            self.refresh_policy();
        }
    }
    pub(super) fn source_action_hint(&self) -> Option<&'static str> {
        if self.selected_panel == 2 && self.source_controls.positioning_visible {
            return Some(
                "Positioning: F9 settings · s sources · g/J/K global · u/U/I accounts · v/V/Y positions · a apply while CLOSED · Ctrl+P public feed",
            );
        }
        (self.selected_panel == 2 && self.source_controls.visible).then_some(
            "Sources: F2-F8 stage · a apply while CLOSED · Ctrl+P public feed · s settings · q quit",
        )
    }
}

pub(super) fn request(client: &UnixOperatorClient) -> Result<ObservationControlsView, String> {
    let deadline = Instant::now() + Duration::from_millis(100);
    super::exchange::remaining(deadline, Instant::now())?;
    let mut io = super::mio_connection::MioConnection::connect(&client.socket)
        .map_err(|e| format!("source controls unavailable: {e}"))?;
    let frame = super::exchange::drive(
        &mut io,
        b"OBSERVATION_CONTROLS\n",
        v2_runtime_core::OBSERVATION_CONTROLS_WIRE_MAX_BYTES,
        deadline,
        Instant::now,
    )?;
    decode_at(&frame, deadline, Instant::now)
}
fn decode_at(
    frame: &str,
    deadline: Instant,
    mut now: impl FnMut() -> Instant,
) -> Result<ObservationControlsView, String> {
    super::exchange::remaining(deadline, now())?;
    let result = if let Some(error) = frame.strip_prefix("ERROR|") {
        Err(error.into())
    } else {
        decode_observation_controls(frame)
    };
    super::exchange::remaining(deadline, now())?;
    result
}
#[cfg(test)]
#[path = "settings_navigation_spec.rs"]
mod navigation_spec;
#[cfg(test)]
#[path = "source_controls_spec.rs"]
mod spec;
