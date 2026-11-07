//! Separate bounded PS1 protocol; legacy operator snapshot bytes are unchanged.
use crate::{
    GlobalAccountPolicyEdit, GlobalAccountPolicyView, GlobalAccountRuntimePolicy as Policy,
    ObservationPolicy, SessionState,
};
/// Absolute response-size ceiling for the scalar operator read model.
pub const GLOBAL_ACCOUNT_POLICY_WIRE_MAX_BYTES: usize = 512;
/// Encode a checked policy view without constructing or applying configuration.
pub fn encode_global_account_policy(v: &GlobalAccountPolicyView) -> Result<String, String> {
    validate(v)?;
    let session = if v.session == SessionState::Closed {
        "C"
    } else {
        "O"
    };
    let fields = [
        "PS1".into(),
        v.schema_version.to_string(),
        v.assessed_at_us.to_string(),
        session.into(),
        u8::from(v.runtime_supported).to_string(),
        u8::from(v.capture_enabled).to_string(),
        u8::from(v.staged_enabled).to_string(),
        v.staged_poll_us.to_string(),
        v.staged_max_age_us.to_string(),
        optional(v.applied_schema_version),
        optional(v.applied_revision),
        optional(v.applied_fingerprint),
        optional(v.applied_enabled.map(u8::from)),
        optional(v.applied_poll_us),
        optional(v.applied_max_age_us),
        v.period_us.to_string(),
        (v.runtime_policy as u8).to_string(),
    ];
    let wire = fields.join("|");
    if wire.len() > GLOBAL_ACCOUNT_POLICY_WIRE_MAX_BYTES {
        return Err(invalid());
    }
    Ok(wire)
}
/// Reject malformed/oversized/version-incompatible policy replies.
pub fn decode_global_account_policy(wire: &str) -> Result<GlobalAccountPolicyView, String> {
    if wire.len() > GLOBAL_ACCOUNT_POLICY_WIRE_MAX_BYTES || !wire.is_ascii() {
        return Err(invalid());
    }
    let f: Vec<_> = wire.split('|').collect();
    if f.len() != 17 || f[0] != "PS1" {
        return Err(invalid());
    }
    let v = GlobalAccountPolicyView {
        schema_version: number(f[1])?,
        assessed_at_us: number(f[2])?,
        session: match f[3] {
            "C" => SessionState::Closed,
            "O" => SessionState::Open,
            _ => return Err(invalid()),
        },
        runtime_supported: boolean(f[4])?,
        capture_enabled: boolean(f[5])?,
        staged_enabled: boolean(f[6])?,
        staged_poll_us: number(f[7])?,
        staged_max_age_us: number(f[8])?,
        applied_schema_version: maybe(f[9])?,
        applied_revision: maybe(f[10])?,
        applied_fingerprint: maybe(f[11])?,
        applied_enabled: if f[12] == "-" {
            None
        } else {
            Some(boolean(f[12])?)
        },
        applied_poll_us: maybe(f[13])?,
        applied_max_age_us: maybe(f[14])?,
        period_us: number(f[15])?,
        runtime_policy: match f[16] {
            "0" => Policy::Unapplied,
            "1" => Policy::Disabled,
            "2" => Policy::RequiresApply,
            "3" => Policy::Current,
            _ => return Err(invalid()),
        },
    };
    validate(&v)?;
    Ok(v)
}
fn validate(v: &GlobalAccountPolicyView) -> Result<(), String> {
    let valid_timing = |poll: u64, age: u64| {
        (v.period_us..=86_400_000_000).contains(&poll)
            && poll.checked_add(v.period_us).is_some_and(|min| age >= min)
    };
    if v.schema_version != 1
        || v.period_us != ObservationPolicy::POSITIONING_PERIOD_US
        || !valid_timing(v.staged_poll_us, v.staged_max_age_us)
    {
        return Err(invalid());
    }
    match v.applied_schema_version {
        None => {
            if v.applied_revision.is_some()
                || v.applied_fingerprint.is_some()
                || v.applied_enabled.is_some()
                || v.applied_poll_us.is_some()
                || v.applied_max_age_us.is_some()
                || v.runtime_policy != Policy::Unapplied
            {
                return Err(invalid());
            }
        }
        Some(schema) => {
            if schema == 0
                || v.applied_revision.is_none_or(|rev| rev == 0)
                || v.applied_fingerprint.is_none()
                || v.applied_enabled.is_none()
            {
                return Err(invalid());
            }
            let enabled = v.applied_enabled == Some(true);
            let expected = if !enabled {
                Policy::Disabled
            } else if schema < 9 {
                Policy::RequiresApply
            } else {
                Policy::Current
            };
            if v.runtime_policy != expected {
                return Err(invalid());
            }
            if schema < 9 {
                if v.applied_poll_us.is_some() || v.applied_max_age_us.is_some() {
                    return Err(invalid());
                }
            } else if !v
                .applied_poll_us
                .zip(v.applied_max_age_us)
                .is_some_and(|(poll, age)| valid_timing(poll, age))
            {
                return Err(invalid());
            }
        }
    }
    Ok(())
}
fn invalid() -> String {
    "invalid global-account policy PS1".into()
}
fn optional<T: ToString>(value: Option<T>) -> String {
    value.map_or_else(|| "-".into(), |v| v.to_string())
}
fn number<T: std::str::FromStr>(s: &str) -> Result<T, String> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid());
    }
    s.parse().map_err(|_| invalid())
}
fn maybe<T: std::str::FromStr>(s: &str) -> Result<Option<T>, String> {
    if s == "-" {
        Ok(None)
    } else {
        number(s).map(Some)
    }
}
fn boolean(s: &str) -> Result<bool, String> {
    match s {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(invalid()),
    }
}
/// Stable wire token for an explicitly typed candidate edit.
pub fn encode_global_account_policy_edit(edit: GlobalAccountPolicyEdit) -> &'static str {
    match edit {
        GlobalAccountPolicyEdit::Toggle => "GLOBAL_ACCOUNT_TOGGLE",
        GlobalAccountPolicyEdit::CyclePoll => "GLOBAL_ACCOUNT_POLL_NEXT",
        GlobalAccountPolicyEdit::CycleMaxAge => "GLOBAL_ACCOUNT_AGE_NEXT",
    }
}
/// Unknown tokens are never interpreted as another operator action.
pub fn decode_global_account_policy_edit(token: &str) -> Option<GlobalAccountPolicyEdit> {
    match token {
        "GLOBAL_ACCOUNT_TOGGLE" => Some(GlobalAccountPolicyEdit::Toggle),
        "GLOBAL_ACCOUNT_POLL_NEXT" => Some(GlobalAccountPolicyEdit::CyclePoll),
        "GLOBAL_ACCOUNT_AGE_NEXT" => Some(GlobalAccountPolicyEdit::CycleMaxAge),
        _ => None,
    }
}
