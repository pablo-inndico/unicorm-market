use super::{
    ArchivePrefixAck, ArchivePrefixReference, ArchiveScopeId, MAX_BYTES, MAX_FRAME,
    manifest::{Manifest, unhex},
    publication::prefix_path,
    record,
};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{BufReader, Read},
    path::Path,
};
use v2_market_observation::continuation::{CoveragePrecision, HistoryCoverage};
use v2_runtime_core::SharedSettingsSnapshot;

pub(super) struct Stats {
    pub(super) count: u64,
}

pub(super) fn scan_data(
    path: &Path,
    settings: &SharedSettingsSnapshot,
    scope: ArchiveScopeId,
    cohort: u64,
    manifest: &Manifest,
) -> Result<Stats, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let length = file.metadata().map_err(|e| e.to_string())?.len();
    if length > MAX_BYTES || length != manifest.data_bytes {
        return Err("archive data length mismatch".into());
    }
    let expected = record::header(settings, scope, cohort);
    let mut reader = BufReader::with_capacity(MAX_FRAME, file);
    let mut header = vec![0; expected.len()];
    reader.read_exact(&mut header).map_err(|e| e.to_string())?;
    if header != expected {
        return Err("archive data identity mismatch".into());
    }
    let mut hasher = Sha256::new();
    hasher.update(&header);
    let mut count = 0_u64;
    let mut bytes_read = header.len() as u64;
    let mut omissions = HistoryCoverage::new();
    let mut max_observed = 0;
    let mut body = vec![0; MAX_FRAME];
    loop {
        let mut size = [0; 4];
        if reader.read(&mut size[..1]).map_err(|e| e.to_string())? == 0 {
            break;
        }
        reader
            .read_exact(&mut size[1..])
            .map_err(|e| e.to_string())?;
        let n = u32::from_le_bytes(size) as usize;
        if n == 0 || n > MAX_FRAME {
            return Err("invalid archive frame length".into());
        }
        bytes_read = bytes_read
            .checked_add(4 + n as u64)
            .filter(|v| *v <= MAX_BYTES)
            .ok_or("archive byte limit")?;
        reader
            .read_exact(&mut body[..n])
            .map_err(|e| e.to_string())?;
        let (sequence, row) = record::decode(&body[..n], settings)?;
        count = count
            .checked_add(1)
            .ok_or("archive record count overflow")?;
        if sequence != count {
            return Err("archive detail sequence gap or duplicate".into());
        }
        omissions.record_omission(row.omitted_rows, row.omitted_transitions);
        max_observed = max_observed.max(row.observed_at_us);
        hasher.update(size);
        hasher.update(&body[..n]);
    }
    let digest: [u8; 32] = hasher.finalize().into();
    if bytes_read != length || digest != unhex(&manifest.data_sha256)? {
        return Err("archive data checksum mismatch".into());
    }
    let summary = manifest.cohort_summary.value()?;
    validate_detail_totals(count, omissions, max_observed, summary)?;
    Ok(Stats { count })
}

pub(super) fn validate_detail_totals(
    count: u64,
    known: HistoryCoverage,
    max_observed: u64,
    summary: super::ArchiveCohortSummary,
) -> Result<(), String> {
    summary.validate()?;
    if summary.accepted_details != count
        || summary.closed_at_us < max_observed
        || summary.omissions.omitted_rows() < known.omitted_rows()
        || summary.omissions.omitted_transitions() < known.omitted_transitions()
        || known.precision() == CoveragePrecision::LowerBound
            && summary.omissions.precision() == CoveragePrecision::Exact
    {
        return Err("archive consumed/accepted or coverage mismatch".into());
    }
    if summary.unavailable_details == 0
        && summary.attempt_precision == CoveragePrecision::Exact
        && summary.omissions != known
    {
        return Err("archive complete detail disagrees with omission counts".into());
    }
    Ok(())
}

pub(super) fn load_manifest(
    anchor: &Path,
    settings: &SharedSettingsSnapshot,
    reference: ArchivePrefixReference,
) -> Result<Manifest, String> {
    let path = prefix_path(anchor, settings, reference.scope, reference.cohort).join("PREFIX.json");
    let mut bytes = Vec::with_capacity(1024);
    File::open(path)
        .map_err(|e| e.to_string())?
        .take(MAX_FRAME as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > MAX_FRAME || <[u8; 32]>::from(Sha256::digest(&bytes)) != reference.digest {
        return Err("archive manifest bound or checksum mismatch".into());
    }
    let m: Manifest = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if m.schema_version != 1
        || !m.complete
        || m.scope_nonce != reference.scope.nonce
        || m.scope_epoch != reference.scope.epoch
        || m.cohort != reference.cohort
        || m.settings_revision != settings.revision()
        || m.settings_fingerprint != settings.fingerprint()
    {
        return Err("archive manifest identity or schema mismatch".into());
    }
    let stats = scan_data(
        &prefix_path(anchor, settings, reference.scope, reference.cohort).join("loss.data"),
        settings,
        reference.scope,
        reference.cohort,
        &m,
    )?;
    debug_assert_eq!(stats.count, m.cohort_summary.value()?.accepted_details);
    m.cumulative_summary.value()?;
    Ok(m)
}

/// Verifies an EXPECTED committed dependency, never a discovered filename.
/// Stream verification is iterative and bounded in memory; chain work is
/// linear in the referenced historical cohorts, never a live admission call.
pub fn verify_archive_prefix(
    anchor: &Path,
    settings: SharedSettingsSnapshot,
    reference: ArchivePrefixReference,
) -> Result<ArchivePrefixAck, String> {
    let anchor = anchor.canonicalize().map_err(|e| e.to_string())?;
    let original = load_manifest(&anchor, &settings, reference)?;
    let mut current = original.clone();
    loop {
        let summary = current.cohort_summary.value()?;
        if current.cohort == 1 {
            if current.previous_manifest_sha256.is_some()
                || summary != current.cumulative_summary.value()?
            {
                return Err("invalid first archive cohort".into());
            }
            break;
        }
        let digest = unhex(
            current
                .previous_manifest_sha256
                .as_deref()
                .ok_or("missing archive predecessor")?,
        )?;
        let previous_ref =
            ArchivePrefixReference::new(reference.scope, current.cohort - 1, digest)?;
        let previous = load_manifest(&anchor, &settings, previous_ref)?;
        if summary.following(Some(previous.cumulative_summary.value()?))?
            != current.cumulative_summary.value()?
        {
            return Err("archive cumulative coverage mismatch".into());
        }
        current = previous;
    }
    Ok(ArchivePrefixAck {
        anchor,
        reference,
        settings,
        cohort_summary: original.cohort_summary.value()?,
        cumulative: original.cumulative_summary.value()?,
    })
}
