use super::{ArchiveScopeId, MAX_BYTES};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
use v2_runtime_core::SharedSettingsSnapshot;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Point {
    AppendLengthWritten,
    DirectoryReady(usize),
    DirectorySynced(usize),
    LeaseCreated,
    DataSynced,
    DataPublished,
    DataDirectorySynced,
    ManifestSynced,
    ManifestPublished,
    FinalDirectorySynced,
}

pub(super) fn prefix_path(
    anchor: &Path,
    settings: &SharedSettingsSnapshot,
    scope: ArchiveScopeId,
    cohort: u64,
) -> PathBuf {
    components(settings, scope, cohort)
        .iter()
        .fold(anchor.to_path_buf(), |path, name| path.join(name))
}
fn components(
    settings: &SharedSettingsSnapshot,
    scope: ArchiveScopeId,
    cohort: u64,
) -> [String; 4] {
    [
        format!(
            "settings-{}-{:016x}",
            settings.revision(),
            settings.fingerprint()
        ),
        "unbound".into(),
        format!("scope-{:016x}-{:016x}", scope.nonce, scope.epoch),
        format!("prefix-{cohort:020}"),
    ]
}
pub(super) fn hierarchy(
    anchor: &Path,
    settings: &SharedSettingsSnapshot,
    scope: ArchiveScopeId,
    cohort: u64,
    observe: &mut impl FnMut(Point) -> Result<(), String>,
) -> Result<PathBuf, String> {
    if !anchor.is_dir() {
        return Err("archive anchor must already exist and be durable".into());
    }
    let mut parent = anchor.to_path_buf();
    for (index, name) in components(settings, scope, cohort).iter().enumerate() {
        let child = parent.join(name);
        match fs::create_dir(&child) {
            Ok(()) => {}
            Err(e)
                if e.kind() == std::io::ErrorKind::AlreadyExists
                    && fs::symlink_metadata(&child).is_ok_and(|m| m.file_type().is_dir()) => {}
            Err(e) => return Err(e.to_string()),
        }
        observe(Point::DirectoryReady(index))?;
        sync_dir(&parent)?; // repeat even if an earlier attempt already created it
        observe(Point::DirectorySynced(index))?;
        parent = child;
    }
    Ok(parent)
}
pub(super) struct Lease {
    path: PathBuf,
    _file: File,
}
impl Lease {
    pub(super) fn acquire(
        root: &Path,
        observe: &mut impl FnMut(Point) -> Result<(), String>,
    ) -> Result<Self, String> {
        let path = root.join(".archive-writer.lock");
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|e| e.to_string())?;
        let owned = Self { path, _file: file };
        observe(Point::LeaseCreated)?; // ownership already exists across unwind
        Ok(owned)
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

pub(super) fn sync_dir(path: &Path) -> Result<(), String> {
    File::open(path)
        .and_then(|dir| dir.sync_all())
        .map_err(|e| e.to_string())
}

pub(super) fn digest_file(path: &Path) -> Result<(u64, [u8; 32]), String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    let mut count = 0_u64;
    let mut bytes = [0; 16 * 1024];
    loop {
        let n = file.read(&mut bytes).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        count = count
            .checked_add(n as u64)
            .filter(|n| *n <= MAX_BYTES)
            .ok_or("archive artifact exceeds byte bound")?;
        hash.update(&bytes[..n]);
    }
    Ok((count, hash.finalize().into()))
}
pub(super) fn publish(
    temporary: &Path,
    final_path: &Path,
    length: u64,
    hash: [u8; 32],
) -> Result<(), String> {
    match fs::hard_link(temporary, final_path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            if !fs::symlink_metadata(final_path)
                .map_err(|e| e.to_string())?
                .file_type()
                .is_file()
            {
                return Err("immutable archive artifact is not a regular file".into());
            }
            if digest_file(final_path)? != (length, hash) {
                return Err("immutable archive artifact conflicts".into());
            }
        }
        Err(e) => return Err(e.to_string()),
    }
    OpenOptions::new()
        .read(true)
        .write(true)
        .open(final_path)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())
}
pub(super) fn write_manifest(
    file: &mut Option<File>,
    written: &mut bool,
    path: &Path,
    bytes: &[u8],
) -> Result<(), String> {
    if file.is_none() {
        *file = Some(
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
                .map_err(|e| e.to_string())?,
        );
    }
    let file = file.as_mut().unwrap();
    if !*written {
        // ONLY our unpublished temporary; a published inode is never rewritten
        file.set_len(0)
            .and_then(|()| file.seek(SeekFrom::Start(0)))
            .map_err(|e| e.to_string())?;
        file.write_all(bytes).map_err(|e| e.to_string())?;
    }
    file.sync_all().map_err(|e| e.to_string())?;
    *written = true;
    Ok(())
}
