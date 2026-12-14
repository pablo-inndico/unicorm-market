//! Append-only canonical adaptive policy. No separate internal Settings DTO.
use super::*;
pub(super) const SCHEMA_VERSION: u32 = 11;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AdaptiveModelPolicy {
    pub enabled: bool,
    pub update_interval_us: DurationMicros,
    pub retention_us: DurationMicros,
    pub minimum_pairs: usize,
}
impl Default for AdaptiveModelPolicy {
    fn default() -> Self {
        Self {
            enabled: false,
            update_interval_us: 1_800_000_000,
            retention_us: 7_200_000_000,
            minimum_pairs: 10,
        }
    }
}
impl AdaptiveModelPolicy {
    pub fn valid(&self) -> bool {
        self.update_interval_us > 0
            && self.update_interval_us <= 86_400_000_000
            && self.retention_us > 0
            && self.retention_us <= 86_400_000_000
            && (1..=4096).contains(&self.minimum_pairs)
    }
}
pub(super) fn fields(c: &SettingsCandidate) -> [String; 4] {
    let p = &c.adaptive_model;
    [
        u8::from(p.enabled).to_string(),
        p.update_interval_us.to_string(),
        p.retention_us.to_string(),
        p.minimum_pairs.to_string(),
    ]
}
pub(super) fn decode(f: &[&str], schema: u32) -> Result<AdaptiveModelPolicy, SettingsError> {
    if schema != SCHEMA_VERSION {
        return Ok(AdaptiveModelPolicy::default());
    }
    Ok(AdaptiveModelPolicy {
        enabled: match f[80] {
            "0" => false,
            "1" => true,
            _ => return Err(SettingsError::CorruptRecord),
        },
        update_interval_us: f[81].parse().map_err(|_| SettingsError::CorruptRecord)?,
        retention_us: f[82].parse().map_err(|_| SettingsError::CorruptRecord)?,
        minimum_pairs: f[83].parse().map_err(|_| SettingsError::CorruptRecord)?,
    })
}
pub(super) fn hash(c: &SettingsCandidate) -> u64 {
    let mut bytes = fingerprint::canonical_v8_bytes(c).replacen("settings-v8", "settings-v11", 1);
    for f in positioning::fields(c)
        .into_iter()
        .chain(book_analysis::fields(c))
        .chain(fields(c))
    {
        bytes.push('|');
        bytes.push_str(&f);
    }
    fingerprint::fnv1a64(bytes.as_bytes())
}
