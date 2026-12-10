use super::super::{
    ObservationPolicy, SETTINGS_SCHEMA_VERSION_V8, SettingsCandidate, SettingsError, fingerprint,
};

pub(super) struct SliceCPolicy {
    pub(super) funding_enabled: bool,
    pub(super) basis_enabled: bool,
    pub(super) funding_poll_us: u64,
    pub(super) funding_stale_us: u64,
    pub(super) basis_poll_us: u64,
    pub(super) basis_stale_us: u64,
}

pub(super) fn append(fields: &mut Vec<String>, candidate: &SettingsCandidate) {
    fields.extend(fingerprint::slice_c_policy_fields(candidate));
}

pub(super) fn decode(fields: &[&str], schema_version: u32) -> Result<SliceCPolicy, SettingsError> {
    let defaults = ObservationPolicy::disabled();
    if !matches!(
        schema_version,
        SETTINGS_SCHEMA_VERSION_V8
            | super::super::positioning::SCHEMA_VERSION
            | super::super::book_analysis::SCHEMA_VERSION
            | super::super::adaptive_model::SCHEMA_VERSION
    ) {
        return Ok(SliceCPolicy {
            funding_enabled: defaults.funding_policy_sampler_enabled,
            basis_enabled: defaults.provider_basis_sampler_enabled,
            funding_poll_us: defaults.funding_policy_poll_us,
            funding_stale_us: defaults.funding_policy_stale_after_us,
            basis_poll_us: defaults.provider_basis_poll_us,
            basis_stale_us: defaults.provider_basis_stale_after_us,
        });
    }
    Ok(SliceCPolicy {
        funding_enabled: boolean(fields[61])?,
        basis_enabled: boolean(fields[62])?,
        funding_poll_us: integer(fields[63])?,
        funding_stale_us: integer(fields[64])?,
        basis_poll_us: integer(fields[65])?,
        basis_stale_us: integer(fields[66])?,
    })
}

fn boolean(value: &str) -> Result<bool, SettingsError> {
    match value {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(SettingsError::CorruptRecord),
    }
}

fn integer(value: &str) -> Result<u64, SettingsError> {
    value.parse().map_err(|_| SettingsError::CorruptRecord)
}
