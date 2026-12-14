//! Off-path model artifact adapter; inference never depends on this package.
mod bounded;
mod codec;
mod wire;
pub use codec::{decode_artifact, encode_artifact};

mod file;
mod load;
mod source;
mod worker;
pub use file::start_file_artifact;
pub use load::{
    ARTIFACT_LOAD_RESERVE, ARTIFACT_LOAD_TIMEOUT, ArtifactLoadHandle, ArtifactLoadPoll,
    artifact_loader_busy, artifact_loader_reserved_bytes, start_artifact_reader,
};
pub use source::ArtifactByteReader;
