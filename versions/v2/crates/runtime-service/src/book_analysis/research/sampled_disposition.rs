//! One exhaustive answer to "does this rejected native read end the study?".
//!
//! The sampled driver already suspends, censors and excludes the transient
//! cases it can recover from (Stale, InvalidBook, MissingInput, one
//! FutureInput or GenerationChanged read) before returning `Ok(None)`. A
//! reason that still reaches the worker is classified here. The `match` has
//! no wildcard on purpose: a new `InputReason` fails to compile until someone
//! decides whether it degrades or ends the run, instead of that decision being
//! made for the first time by a live campaign.
use v2_analysis_contracts::InputReason;

/// What the sampled worker does with a reason returned by `driver.poll`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Disposition {
    /// Contention or ordering only: skip this read, keep the study running.
    Degrade,
    /// Integrity or unrecovered input: stop with `SAMPLED_NATIVE_<reason>`.
    Terminal,
}

pub(super) fn disposition(reason: InputReason) -> Disposition {
    use InputReason as R;
    match reason {
        R::Capacity | R::OutOfOrder => Disposition::Degrade,
        // Reached only when the driver's own suspension could not absorb them
        // (for example a real study-clock reversal), so they stay terminal.
        R::FutureInput
        | R::GenerationChanged
        | R::Stale
        | R::InvalidBook
        | R::MissingInput
        | R::Warming
        | R::IncompleteCoverage
        | R::Discontinuous
        | R::SourceLimited
        | R::SkewExceeded => Disposition::Terminal,
        // Identity, provenance and contract mismatches (user decision 2026-12-07).
        R::None
        | R::UnsupportedSchema
        | R::ForeignSettings
        | R::WrongUnit
        | R::WrongDefinition
        | R::WrongScope
        | R::WrongHorizon
        | R::WrongSource
        | R::MissingProvenance
        | R::NonFinite
        | R::OutOfRange
        | R::WrongModel
        | R::NotAdmitted
        | R::InvalidRange
        | R::MissingArtifact => Disposition::Terminal,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use InputReason as R;

    #[test]
    fn only_contention_and_ordering_degrade_as_before() {
        let degrade = [R::Capacity, R::OutOfOrder];
        let terminal = [
            R::None,
            R::UnsupportedSchema,
            R::ForeignSettings,
            R::WrongUnit,
            R::WrongDefinition,
            R::WrongScope,
            R::WrongHorizon,
            R::WrongSource,
            R::MissingProvenance,
            R::GenerationChanged,
            R::FutureInput,
            R::Stale,
            R::Warming,
            R::InvalidBook,
            R::IncompleteCoverage,
            R::Discontinuous,
            R::SourceLimited,
            R::SkewExceeded,
            R::MissingInput,
            R::NonFinite,
            R::OutOfRange,
            R::WrongModel,
            R::NotAdmitted,
            R::InvalidRange,
            R::MissingArtifact,
        ];
        assert_eq!(degrade.len() + terminal.len(), 27, "every reason is listed");
        for reason in degrade {
            assert_eq!(disposition(reason), Disposition::Degrade, "{reason:?}");
        }
        for reason in terminal {
            assert_eq!(disposition(reason), Disposition::Terminal, "{reason:?}");
        }
    }
}
