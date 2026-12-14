//! File open/read is performed only by the single optional off-path loader.
use crate::{ArtifactLoadHandle, load::start_factory};
use std::{
    fs::{File, OpenOptions},
    io,
    mem::size_of,
    path::Path,
};
use v2_analysis_contracts::{ArtifactError, ArtifactLoadRequest, InputReason};
fn error(e: io::Error) -> ArtifactError {
    if e.kind() == io::ErrorKind::NotFound {
        InputReason::MissingArtifact.into()
    } else {
        ArtifactError::Io
    }
}
pub fn start_file_artifact(
    path: &Path,
    request: ArtifactLoadRequest,
) -> Result<ArtifactLoadHandle, ArtifactError> {
    if path.as_os_str().len() > 4096 {
        return Err(InputReason::Capacity.into());
    }
    let path = path.to_path_buf();
    let source_bytes = size_of::<File>() + size_of::<std::path::PathBuf>() + path.capacity() + 64;
    start_factory(
        move || {
            let mut options = OpenOptions::new();
            options.read(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW | libc::O_CLOEXEC);
            }
            let file = options.open(&path).map_err(error)?;
            let meta = file.metadata().map_err(error)?;
            if !meta.is_file() {
                return Err(ArtifactError::UnsupportedFile);
            }
            if meta.len() > v2_analysis_contracts::MAX_ARTIFACT_BYTES as u64 {
                return Err(InputReason::Capacity.into());
            }
            Ok(file)
        },
        source_bytes,
        request,
    )
}
