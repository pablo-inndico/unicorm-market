use std::{fs, path::Path};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub(crate) const CAPTURE_COMPLETION_SCHEMA_VERSION: u32 = 1;
pub(crate) const ACTIVE_CAPTURE_MARKER: &str = "run.active";

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct CaptureRunCompletion {
    pub(crate) schema_version: u32,
    pub(crate) capture_run_id: String,
    pub(crate) complete: bool,
    pub(crate) segment_count: u64,
    pub(crate) manifest_root_sha256: String,
}

pub(crate) fn manifest_root(run_root: &Path) -> Result<(u64, String), String> {
    let mut manifests = fs::read_dir(run_root)
        .map_err(|error| error.to_string())?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().ends_with(".manifest.json"))
        })
        .collect::<Vec<_>>();
    manifests.sort();
    let mut digest = Sha256::new();
    for path in &manifests {
        let name = path
            .file_name()
            .ok_or_else(|| "manifest path has no filename".to_owned())?
            .to_string_lossy();
        let bytes = fs::read(path).map_err(|error| error.to_string())?;
        digest.update((name.len() as u64).to_le_bytes());
        digest.update(name.as_bytes());
        digest.update((bytes.len() as u64).to_le_bytes());
        digest.update(bytes);
    }
    Ok((manifests.len() as u64, format!("{:x}", digest.finalize())))
}

pub(crate) fn verified_completion(run_root: &Path) -> Result<CaptureRunCompletion, String> {
    if run_root.join(ACTIVE_CAPTURE_MARKER).exists() || run_root.join("run.abandoned.json").exists()
    {
        return Err("capture run is active or abandoned".to_owned());
    }
    let marker: CaptureRunCompletion = fs::read(run_root.join("run.complete.json"))
        .map_err(|error| error.to_string())
        .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|error| error.to_string()))?;
    let expected_id = run_root.file_name().unwrap_or_default().to_string_lossy();
    if marker.schema_version != CAPTURE_COMPLETION_SCHEMA_VERSION
        || !marker.complete
        || marker.capture_run_id != expected_id
    {
        return Err("capture completion identity is invalid".to_owned());
    }
    let (segment_count, manifest_root_sha256) = manifest_root(run_root)?;
    if marker.segment_count != segment_count || marker.manifest_root_sha256 != manifest_root_sha256
    {
        return Err("capture completion root disagrees with manifests".to_owned());
    }
    Ok(marker)
}
