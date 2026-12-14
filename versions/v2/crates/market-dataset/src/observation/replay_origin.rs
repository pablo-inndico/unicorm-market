//! Private physical-row evidence, separate from legacy diagnostic strings.

#[derive(Debug)]
pub(super) struct RecordReplayError<E> {
    pub record_index: Option<usize>,
    pub error: E,
}

/// Original local capture positions; structural failures intentionally use None.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LocalReplayOrigin {
    Record(usize),
    Loss(usize),
    HistoricalDisposition(usize),
}

#[derive(Debug)]
pub(crate) struct LocatedReplayError<E> {
    pub origin: Option<LocalReplayOrigin>,
    pub error: E,
}

pub(super) fn locate<T, E>(
    apply: impl FnOnce(&mut Option<LocalReplayOrigin>) -> Result<T, E>,
) -> Result<T, LocatedReplayError<E>> {
    let mut origin = None;
    apply(&mut origin).map_err(|error| LocatedReplayError { origin, error })
}
