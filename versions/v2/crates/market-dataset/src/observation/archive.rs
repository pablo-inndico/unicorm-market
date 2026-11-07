//! Synchronous, actor-owned immutable omission-prefix storage. The caller must
//! supply a preexisting durable directory anchor and the SAME full Settings Arc.
//! No runtime caller, cohort gate, retention deletion or background actor lives
//! here. A sealed summary is not by itself proof of live publisher quiescence.

mod identity;
mod manifest;
mod publication;
mod reader;
mod record;
mod writer;

pub use identity::{
    ArchiveCohortSummary, ArchivePrefixAck, ArchivePrefixReference, ArchiveScopeId,
};
pub use reader::verify_archive_prefix;
pub use record::{ArchiveOmissionKind, ArchiveOmissionReason, ArchiveOmissionRecord};
pub use writer::ArchivePrefixWriter;

pub(super) const MAX_BYTES: u64 = 16 * 1024 * 1024;
pub(super) const MAX_FRAME: usize = 16 * 1024;

#[cfg(test)]
#[path = "archive_spec.rs"]
mod spec;
