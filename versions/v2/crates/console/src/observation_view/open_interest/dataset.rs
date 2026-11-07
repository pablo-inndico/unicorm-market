use super::{boolean, number};
use ratatui::{
    style::{Color, Style},
    text::{Line, Span},
};

#[derive(Clone, Debug, PartialEq)]
pub(super) struct DatasetView {
    capture: Option<String>,
    state: &'static str,
    lifecycle: Option<&'static str>,
    persisted: u64,
    dropped: u64,
    available: bool,
    revision: u64,
    fingerprint: u64,
}

pub(super) fn parse(
    fields: &[&str],
    revision: u64,
    fingerprint: u64,
) -> Result<DatasetView, String> {
    if fields.len() != 82 || fields[74] != "d" || number::<u16>(fields, 77)? != 6 {
        return Err("invalid historical dataset companion".into());
    }
    let state_code = number::<u8>(fields, 75)?;
    let state = match state_code {
        0 => "SOURCE_DISABLED",
        1 => "RECORDING_DISABLED",
        2 => "BASE_CAPTURE_UNAVAILABLE",
        3 => "RECORDER_START_FAILED",
        4 => "RECORDER_UNAVAILABLE",
        5 => "RECORDER_SATURATED",
        6 => "READY",
        _ => return Err("unknown historical recorder state".into()),
    };
    let capture = if fields[76].is_empty() {
        None
    } else {
        let value = fields[76];
        if value.len() > 128
            || !value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err("invalid linked capture identity".into());
        }
        Some(value.to_owned())
    };
    let lifecycle_code = number::<u8>(fields, 80)?;
    let observed_lifecycle = match lifecycle_code {
        0 => "NEVER_STARTED",
        1 => "STARTING",
        2 => "RUNNING",
        3 => "TERMINAL",
        _ => return Err("unknown historical writer lifecycle".into()),
    };
    let persisted = number(fields, 78)?;
    let dropped = number(fields, 79)?;
    let available = boolean(fields, 81)?;
    if (capture.is_none() && (persisted != 0 || dropped != 0 || lifecycle_code != 0 || available))
        || (state_code <= 2 && capture.is_some())
        || (state_code == 6 && (capture.is_none() || !available || lifecycle_code != 2))
        || ((state_code == 0) == boolean(fields, 50)?)
    {
        return Err("incoherent historical dataset companion".into());
    }
    Ok(DatasetView {
        lifecycle: capture.as_ref().map(|_| observed_lifecycle),
        capture,
        state,
        persisted,
        dropped,
        available,
        revision,
        fingerprint,
    })
}

pub(super) fn lines(view: Option<&DatasetView>) -> Vec<Line<'static>> {
    let Some(view) = view else {
        return vec![Line::from(Span::styled(
            " Linked dataset       identity unavailable · legacy schema",
            Style::default().fg(Color::DarkGray),
        ))];
    };
    let identity = view
        .capture
        .as_ref()
        .map_or_else(|| "NOT_ATTACHED".to_owned(), |id| format!("capture={id}"));
    let color = match view.state {
        "READY" => Color::Green,
        "SOURCE_DISABLED" | "RECORDING_DISABLED" => Color::DarkGray,
        "RECORDER_SATURATED" => Color::Yellow,
        _ => Color::Red,
    };
    vec![
        Line::from(format!(
            " Linked dataset       {identity} · settings {}/{:016x} · family HistoricalOpenInterest",
            view.revision, view.fingerprint
        )),
        Line::from(Span::styled(
            format!(
                " Capture recorder     {} · writer {} · available {} · capture persisted {} · capture dropped {}",
                view.state,
                view.lifecycle.unwrap_or("NOT_ATTACHED"),
                view.available,
                view.persisted,
                view.dropped
            ),
            Style::default().fg(color),
        )),
    ]
}
