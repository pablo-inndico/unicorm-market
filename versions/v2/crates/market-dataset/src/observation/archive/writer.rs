use super::{
    ArchiveCohortSummary, ArchiveOmissionRecord, ArchivePrefixAck, ArchivePrefixReference,
    ArchiveScopeId, MAX_BYTES,
    manifest::Manifest,
    publication::{self, Lease, Point},
    reader::validate_detail_totals,
    record,
};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
};
use v2_market_observation::continuation::HistoryCoverage;
use v2_runtime_core::SharedSettingsSnapshot;

/// Actor-side synchronous I/O owner; never call from live admission.
pub struct ArchivePrefixWriter {
    anchor: PathBuf,
    root: PathBuf,
    settings: SharedSettingsSnapshot,
    scope: ArchiveScopeId,
    cohort: u64,
    previous: Option<ArchivePrefixAck>,
    data: File,
    hash: Sha256,
    bytes: u64,
    count: u64,
    omissions: HistoryCoverage,
    max_observed: u64,
    broken: bool,
    sealed: Option<Manifest>,
    ack: Option<ArchivePrefixAck>,
    manifest_file: Option<File>,
    manifest_written: bool,
    // Last field: exclusive namespace ownership outlives all writable files.
    _lease: Lease,
}
impl ArchivePrefixWriter {
    /// The anchor must already be durable. This API never creates its ancestors.
    /// Existing prefix identities are not reopened for writing: verify their
    /// expected reference instead. Commit retry uses this retained owner.
    pub fn open(
        anchor: &Path,
        settings: SharedSettingsSnapshot,
        scope: ArchiveScopeId,
        cohort: u64,
        previous: Option<ArchivePrefixAck>,
    ) -> Result<Self, String> {
        Self::open_observed(anchor, settings, scope, cohort, previous, &mut |_| Ok(()))
    }
    pub(super) fn open_observed(
        anchor: &Path,
        settings: SharedSettingsSnapshot,
        scope: ArchiveScopeId,
        cohort: u64,
        previous: Option<ArchivePrefixAck>,
        observe: &mut impl FnMut(Point) -> Result<(), String>,
    ) -> Result<Self, String> {
        let anchor = anchor.canonicalize().map_err(|e| e.to_string())?;
        if cohort == 0
            || previous.as_ref().map_or(cohort != 1, |p| {
                p.reference.scope != scope
                    || p.reference.cohort.checked_add(1) != Some(cohort)
                    || !Arc::ptr_eq(&p.settings, &settings)
                    || p.anchor != anchor
            })
        {
            return Err("invalid archive predecessor or Settings allocation".into());
        }
        if let Some(previous) = &previous {
            // The opaque ACK already verified its older lineage. Recheck the
            // immediate immutable predecessor in THIS namespace, bounded by
            // one prefix; never rescan all history on every new cohort.
            let checked = super::reader::load_manifest(&anchor, &settings, previous.reference)?;
            if checked.cohort_summary.value()? != previous.cohort_summary
                || checked.cumulative_summary.value()? != previous.cumulative
            {
                return Err("archive predecessor ACK no longer matches storage".into());
            }
        }
        let root = publication::hierarchy(&anchor, &settings, scope, cohort, observe)?;
        let lease = Lease::acquire(&root, observe)?;
        if root.join("PREFIX.json").exists() || root.join("loss.data").exists() {
            return Err("immutable archive prefix already exists".into());
        }
        let mut data = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(root.join("loss.partial"))
            .map_err(|e| e.to_string())?;
        let header = record::header(&settings, scope, cohort);
        data.write_all(&header).map_err(|e| e.to_string())?;
        let mut hash = Sha256::new();
        hash.update(&header);
        Ok(Self {
            anchor,
            root,
            settings,
            scope,
            cohort,
            previous,
            data,
            hash,
            bytes: header.len() as u64,
            count: 0,
            omissions: HistoryCoverage::new(),
            max_observed: 0,
            broken: false,
            sealed: None,
            ack: None,
            manifest_file: None,
            manifest_written: false,
            _lease: lease,
        })
    }
    /// Consume one accepted-detail sequence without collecting a full prefix.
    pub fn append(&mut self, sequence: u64, row: ArchiveOmissionRecord) -> Result<(), String> {
        self.append_observed(sequence, row, &mut |_| Ok(()))
    }
    pub(super) fn append_observed(
        &mut self,
        sequence: u64,
        row: ArchiveOmissionRecord,
        observe: &mut impl FnMut(Point) -> Result<(), String>,
    ) -> Result<(), String> {
        if self.broken || self.sealed.is_some() {
            return Err("archive prefix is sealed or failed".into());
        }
        if self.count.checked_add(1) != Some(sequence) {
            return Err("archive detail sequence gap or duplicate".into());
        }
        let body = record::encode(sequence, row, &self.settings)?;
        let size = u32::try_from(body.len())
            .map_err(|_| "archive frame overflow")?
            .to_le_bytes();
        let bytes = self
            .bytes
            .checked_add(4 + body.len() as u64)
            .filter(|n| *n <= MAX_BYTES)
            .ok_or("archive prefix exceeds 16 MiB")?;
        // Latch BEFORE the first byte or callback. Error/unwind after a short
        // write cannot mint a certificate for an apparently unchanged count.
        self.broken = true;
        self.data.write_all(&size).map_err(|e| e.to_string())?;
        observe(Point::AppendLengthWritten)?;
        self.data.write_all(&body).map_err(|e| e.to_string())?;
        self.hash.update(size);
        self.hash.update(&body);
        self.bytes = bytes;
        self.count = sequence;
        self.omissions
            .record_omission(row.omitted_rows, row.omitted_transitions);
        self.max_observed = self.max_observed.max(row.observed_at_us);
        self.broken = false;
        Ok(())
    }
    /// Return an ACK only after the complete data/manifest durability protocol.
    pub fn commit(&mut self, summary: ArchiveCohortSummary) -> Result<ArchivePrefixAck, String> {
        self.commit_observed(summary, &mut |_| Ok(()))
    }
    pub(super) fn commit_observed(
        &mut self,
        summary: ArchiveCohortSummary,
        observe: &mut impl FnMut(Point) -> Result<(), String>,
    ) -> Result<ArchivePrefixAck, String> {
        if self.broken {
            return Err("archive append failed; prefix is not certifiable".into());
        }
        validate_detail_totals(self.count, self.omissions, self.max_observed, summary)?;
        let cumulative = summary.following(self.previous.as_ref().map(|p| p.cumulative))?;
        let digest: [u8; 32] = self.hash.clone().finalize().into();
        let candidate = Manifest::new(
            &self.settings,
            self.scope,
            self.cohort,
            self.bytes,
            digest,
            self.previous.as_ref().map(|p| p.reference.digest),
            summary,
            cumulative,
        );
        if let Some(sealed) = &self.sealed {
            if sealed != &candidate {
                return Err("conflicting archive commit retry".into());
            }
        } else {
            self.sealed = Some(candidate.clone());
        }
        if let Some(ack) = &self.ack {
            return Ok(ack.clone());
        }
        self.data.sync_all().map_err(|e| e.to_string())?;
        observe(Point::DataSynced)?;
        publication::publish(
            &self.root.join("loss.partial"),
            &self.root.join("loss.data"),
            self.bytes,
            digest,
        )?;
        observe(Point::DataPublished)?;
        publication::sync_dir(&self.root)?;
        observe(Point::DataDirectorySynced)?;
        let manifest_bytes = candidate.encode()?;
        let manifest_digest: [u8; 32] = Sha256::digest(&manifest_bytes).into();
        publication::write_manifest(
            &mut self.manifest_file,
            &mut self.manifest_written,
            &self.root.join("manifest.partial"),
            &manifest_bytes,
        )?;
        observe(Point::ManifestSynced)?;
        publication::publish(
            &self.root.join("manifest.partial"),
            &self.root.join("PREFIX.json"),
            manifest_bytes.len() as u64,
            manifest_digest,
        )?;
        observe(Point::ManifestPublished)?;
        publication::sync_dir(&self.root)?;
        observe(Point::FinalDirectorySynced)?;
        let reference = ArchivePrefixReference::new(self.scope, self.cohort, manifest_digest)?;
        let ack = ArchivePrefixAck {
            anchor: self.anchor.clone(),
            reference,
            settings: self.settings.clone(),
            cohort_summary: summary,
            cumulative,
        };
        self.ack = Some(ack.clone());
        // These exact temporary links are ours. Failure leaves only harmless
        // extra names; it does not undo durable final artifacts or their ACK.
        let _ = fs::remove_file(self.root.join("loss.partial"));
        let _ = fs::remove_file(self.root.join("manifest.partial"));
        Ok(ack)
    }
    #[must_use]
    pub fn acknowledgement(&self) -> Option<&ArchivePrefixAck> {
        self.ack.as_ref()
    }
    #[must_use]
    pub fn settings_snapshot(&self) -> &SharedSettingsSnapshot {
        &self.settings
    }
    #[cfg(test)]
    pub(super) fn set_byte_count_for_test(&mut self, bytes: u64) {
        self.bytes = bytes;
    }
    #[cfg(test)]
    pub(super) fn set_data_writable_for_test(&mut self, writable: bool) {
        self.data = OpenOptions::new()
            .read(true)
            .write(writable)
            .open(self.root.join("loss.partial"))
            .unwrap();
    }
}
