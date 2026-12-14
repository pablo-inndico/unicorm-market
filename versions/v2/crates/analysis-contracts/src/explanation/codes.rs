//! Closed stable English codes/text; new InputReason variants require a mapping.
use crate::{InputReason, ThesisRelation};
pub fn explanation_reason(reason: InputReason) -> (&'static str, &'static str) {
    use InputReason::*;
    match reason {
        None => ("NONE", "No qualification failure was reported."),
        UnsupportedSchema => (
            "UNSUPPORTED_SCHEMA",
            "The supplied schema is not supported.",
        ),
        ForeignSettings => (
            "FOREIGN_SETTINGS",
            "The applied Settings allocation does not match.",
        ),
        WrongUnit => ("WRONG_UNIT", "The native measurement unit does not match."),
        WrongDefinition => (
            "WRONG_DEFINITION",
            "The definition or supplied mapping does not match.",
        ),
        WrongScope => ("WRONG_SCOPE", "The represented scope does not match."),
        WrongHorizon => (
            "WRONG_HORIZON",
            "The estimate does not answer the configured horizon.",
        ),
        WrongSource => (
            "WRONG_SOURCE",
            "The required source identity or validity does not match.",
        ),
        MissingProvenance => (
            "MISSING_PROVENANCE",
            "The original input or required source reference is missing.",
        ),
        GenerationChanged => ("GENERATION_CHANGED", "The source generation has changed."),
        OutOfOrder => (
            "OUT_OF_ORDER",
            "The source watermark is superseded or out of order.",
        ),
        FutureInput => (
            "FUTURE_INPUT",
            "The supplied chronology is not causal at this origin.",
        ),
        Stale => ("STALE", "The result or required source has expired."),
        Warming => ("WARMING", "Required retained evidence is still warming."),
        InvalidBook => ("INVALID_BOOK", "The required book reference is invalid."),
        IncompleteCoverage => (
            "INCOMPLETE_COVERAGE",
            "Required evidence coverage is incomplete.",
        ),
        Discontinuous => (
            "DISCONTINUOUS",
            "Required source continuity is not certified.",
        ),
        SourceLimited => ("SOURCE_LIMITED", "The source limitation prevents this use."),
        SkewExceeded => (
            "SKEW_EXCEEDED",
            "Required sources exceed the allowed time skew.",
        ),
        MissingInput => ("MISSING_INPUT", "A required supplied input is absent."),
        NonFinite => ("NON_FINITE", "A required number is not finite."),
        OutOfRange => (
            "OUT_OF_RANGE",
            "A required value or clock is outside its valid range.",
        ),
        Capacity => (
            "CAPACITY",
            "The remaining shared ownership budget is insufficient.",
        ),
        WrongModel => (
            "WRONG_MODEL",
            "The model identity or estimate authority does not match.",
        ),
        NotAdmitted => (
            "NOT_ADMITTED",
            "No matching accepted predictive admission is available.",
        ),
        InvalidRange => ("INVALID_RANGE", "The terminal quantiles are not ordered."),
        MissingArtifact => (
            "MISSING_ARTIFACT",
            "The required trusted model artifact reference is absent.",
        ),
    }
}
pub fn explanation_relation(relation: ThesisRelation) -> (&'static str, &'static str) {
    match relation {
        ThesisRelation::Supporting => (
            "BOOK_FLOW_AGREE",
            "Book and executed flow have matching nonzero signs.",
        ),
        ThesisRelation::Conflicting => (
            "BOOK_FLOW_CONFLICT",
            "Book and executed flow have opposite nonzero signs.",
        ),
        ThesisRelation::NonDirectional => (
            "NO_JOINT_DIRECTION",
            "A measured zero prevents a joint directional sign.",
        ),
        ThesisRelation::Independent => (
            "INDEPENDENT_READING",
            "This reading qualifies independently; joint agreement is unavailable.",
        ),
        ThesisRelation::Context => (
            "CONTEXT_ONLY",
            "This is context, not an additional directional vote.",
        ),
        ThesisRelation::Unavailable => ("MISSING_INPUT", "A required supplied input is absent."),
    }
}
