use super::{ArchiveCohortSummary, ArchiveScopeId, MAX_FRAME};
use serde::{Deserialize, Serialize};
use v2_market_observation::continuation::{CoveragePrecision, HistoryCoverage};
use v2_runtime_core::SharedSettingsSnapshot;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Summary {
    attempted_records: u64,
    accepted_details: u64,
    unavailable_details: u64,
    attempt_precision: u16,
    omitted_rows: u64,
    omitted_transitions: u64,
    omission_precision: u16,
    closed_at_us: u64,
}
impl From<ArchiveCohortSummary> for Summary {
    fn from(v: ArchiveCohortSummary) -> Self {
        Self {
            attempted_records: v.attempted_records,
            accepted_details: v.accepted_details,
            unavailable_details: v.unavailable_details,
            attempt_precision: v.attempt_precision.code(),
            omitted_rows: v.omissions.omitted_rows(),
            omitted_transitions: v.omissions.omitted_transitions(),
            omission_precision: v.omissions.precision().code(),
            closed_at_us: v.closed_at_us,
        }
    }
}
impl Summary {
    pub(super) fn value(&self) -> Result<ArchiveCohortSummary, String> {
        let v = ArchiveCohortSummary {
            attempted_records: self.attempted_records,
            accepted_details: self.accepted_details,
            unavailable_details: self.unavailable_details,
            attempt_precision: CoveragePrecision::from_code(self.attempt_precision)
                .map_err(|_| "unknown archive precision")?,
            omissions: HistoryCoverage::from_counts(
                self.omitted_rows,
                self.omitted_transitions,
                CoveragePrecision::from_code(self.omission_precision)
                    .map_err(|_| "unknown archive omission precision")?,
            ),
            closed_at_us: self.closed_at_us,
        };
        v.validate()?;
        Ok(v)
    }
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Manifest {
    pub(super) schema_version: u16,
    pub(super) scope_nonce: u64,
    pub(super) scope_epoch: u64,
    pub(super) cohort: u64,
    pub(super) settings_revision: u64,
    pub(super) settings_fingerprint: u64,
    pub(super) data_bytes: u64,
    pub(super) data_sha256: String,
    pub(super) previous_manifest_sha256: Option<String>,
    pub(super) cohort_summary: Summary,
    pub(super) cumulative_summary: Summary,
    pub(super) complete: bool,
}
impl Manifest {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        settings: &SharedSettingsSnapshot,
        scope: ArchiveScopeId,
        cohort: u64,
        length: u64,
        digest: [u8; 32],
        previous: Option<[u8; 32]>,
        summary: ArchiveCohortSummary,
        cumulative: ArchiveCohortSummary,
    ) -> Self {
        Self {
            schema_version: 1,
            scope_nonce: scope.nonce,
            scope_epoch: scope.epoch,
            cohort,
            settings_revision: settings.revision(),
            settings_fingerprint: settings.fingerprint(),
            data_bytes: length,
            data_sha256: hex(digest),
            previous_manifest_sha256: previous.map(hex),
            cohort_summary: summary.into(),
            cumulative_summary: cumulative.into(),
            complete: true,
        }
    }
    pub(super) fn encode(&self) -> Result<Vec<u8>, String> {
        let bytes = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        if bytes.len() > MAX_FRAME {
            return Err("archive manifest exceeds 16 KiB".into());
        }
        Ok(bytes)
    }
}
pub(super) fn hex(bytes: [u8; 32]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
pub(super) fn unhex(s: &str) -> Result<[u8; 32], String> {
    if s.len() != 64
        || !s
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("invalid archive digest".into());
    }
    let mut out = [0; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).map_err(|e| e.to_string())?;
    }
    Ok(out)
}
