//! Bounded OC1 side query; legacy snapshot and Settings bytes stay unchanged.
use crate::{ObservationControlsView, ObservationSwitch, SessionState};

/// Maximum OC1 body length, excluding line framing.
pub const OBSERVATION_CONTROLS_WIRE_MAX_BYTES: usize = 512;

/// Encode a coherent external source-policy projection.
pub fn encode_observation_controls(v: &ObservationControlsView) -> Result<String, String> {
    validate(v)?;
    let wire = [
        "OC1".into(),
        v.schema_version.to_string(),
        v.assessed_at_us.to_string(),
        if v.session == SessionState::Closed {
            "C"
        } else {
            "O"
        }
        .into(),
        u8::from(v.runtime_supported).to_string(),
        u8::from(v.capture_enabled).to_string(),
        flags(v.staged_enabled),
        optional(v.applied_schema_version),
        optional(v.applied_revision),
        optional(v.applied_fingerprint),
        v.applied_enabled.map_or_else(|| "-".into(), flags),
    ]
    .join("|");
    if wire.len() > OBSERVATION_CONTROLS_WIRE_MAX_BYTES {
        return Err(invalid());
    }
    Ok(wire)
}

/// Decode only complete, supported OC1 responses with a coherent applied group.
pub fn decode_observation_controls(wire: &str) -> Result<ObservationControlsView, String> {
    if wire.len() > OBSERVATION_CONTROLS_WIRE_MAX_BYTES || !wire.is_ascii() {
        return Err(invalid());
    }
    let f: Vec<_> = wire.split('|').collect();
    if f.len() != 11 || f[0] != "OC1" {
        return Err(invalid());
    }
    let v = ObservationControlsView {
        schema_version: number(f[1])?,
        assessed_at_us: number(f[2])?,
        session: match f[3] {
            "C" => SessionState::Closed,
            "O" => SessionState::Open,
            _ => return Err(invalid()),
        },
        runtime_supported: boolean(f[4])?,
        capture_enabled: boolean(f[5])?,
        staged_enabled: parse_flags(f[6])?,
        applied_schema_version: maybe(f[7])?,
        applied_revision: maybe(f[8])?,
        applied_fingerprint: maybe(f[9])?,
        applied_enabled: if f[10] == "-" {
            None
        } else {
            Some(parse_flags(f[10])?)
        },
    };
    validate(&v)?;
    Ok(v)
}
fn validate(v: &ObservationControlsView) -> Result<(), String> {
    if v.schema_version != 1 {
        return Err(invalid());
    }
    let absent = v.applied_schema_version.is_none()
        && v.applied_revision.is_none()
        && v.applied_fingerprint.is_none()
        && v.applied_enabled.is_none();
    let complete = v.applied_schema_version.is_some_and(|x| x > 0)
        && v.applied_revision.is_some_and(|x| x > 0)
        && v.applied_fingerprint.is_some()
        && v.applied_enabled.is_some();
    if !absent && !complete {
        return Err(invalid());
    }
    Ok(())
}
fn flags(values: [bool; 7]) -> String {
    values
        .into_iter()
        .map(|v| if v { '1' } else { '0' })
        .collect()
}
fn parse_flags(s: &str) -> Result<[bool; 7], String> {
    if s.len() != 7 {
        return Err(invalid());
    }
    let mut out = [false; 7];
    for (i, b) in s.bytes().enumerate() {
        out[i] = match b {
            b'0' => false,
            b'1' => true,
            _ => return Err(invalid()),
        };
    }
    Ok(out)
}
fn optional<T: ToString>(v: Option<T>) -> String {
    v.map_or_else(|| "-".into(), |x| x.to_string())
}
fn maybe<T: std::str::FromStr>(s: &str) -> Result<Option<T>, String> {
    if s == "-" {
        Ok(None)
    } else {
        number(s).map(Some)
    }
}
fn number<T: std::str::FromStr>(s: &str) -> Result<T, String> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid());
    }
    s.parse().map_err(|_| invalid())
}
fn boolean(s: &str) -> Result<bool, String> {
    match s {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(invalid()),
    }
}
fn invalid() -> String {
    "invalid observation controls OC1".into()
}

/// Stable tokens for explicit, single-flag staged edits.
pub fn encode_observation_switch(edit: ObservationSwitch) -> &'static str {
    match edit {
        ObservationSwitch::ExecutedTrades => "OBS_TRADES_TOGGLE",
        ObservationSwitch::RpiDepth => "OBS_RPI_TOGGLE",
        ObservationSwitch::ReferencePrices => "OBS_REFERENCE_TOGGLE",
        ObservationSwitch::CurrentOpenInterest => "OBS_OI_TOGGLE",
        ObservationSwitch::ForcedLiquidations => "OBS_LIQUIDATIONS_TOGGLE",
        ObservationSwitch::HistoricalOpenInterest => "OBS_HISTORY_TOGGLE",
        ObservationSwitch::OperatorAppendix => "OBS_DISPLAY_TOGGLE",
    }
}
/// Unknown tokens never fall back to another action.
pub fn decode_observation_switch(token: &str) -> Option<ObservationSwitch> {
    ObservationSwitch::ALL
        .into_iter()
        .find(|edit| encode_observation_switch(*edit) == token)
}
