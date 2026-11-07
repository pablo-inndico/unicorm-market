use super::super::cursor::RecordCursor;
use super::{ArchiveScopeId, MAX_FRAME};
use v2_market_observation::{
    IdentityProvenance, MarketFamily, ObservationFamily, PairIdentity, ProviderSampleIdentity,
    SourceIdentity, SourceRoute, VenueId,
};
use v2_runtime_core::SharedSettingsSnapshot;

/// What was omitted, not a new market-data class or provider value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ArchiveOmissionKind {
    ProviderRows,
    StateTransitions,
    OperationalQuality,
}
/// Recording disposition; disabled intent is distinct from requested failure.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ArchiveOmissionReason {
    NoRecorder,
    NoOwner,
    IngressLoss,
    StaleSourceSettings,
    RecordingDisabled,
    MetadataLoss,
}

/// Immutable omission context. Original provenance is never replaced by the
/// archive owner's Settings identity; no price/quantity payload is fabricated.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ArchiveOmissionRecord {
    pub family: ObservationFamily,
    pub original: Option<ProviderSampleIdentity>,
    pub kind: ArchiveOmissionKind,
    pub reason: ArchiveOmissionReason,
    pub omitted_rows: u64,
    pub omitted_transitions: u64,
    pub observed_at_us: u64,
}

impl ArchiveOmissionKind {
    /// Closed archive vocabulary, not an existing observation schema code.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::ProviderRows => 1,
            Self::StateTransitions => 2,
            Self::OperationalQuality => 3,
        }
    }
    pub fn from_code(code: u8) -> Result<Self, String> {
        match code {
            1 => Ok(Self::ProviderRows),
            2 => Ok(Self::StateTransitions),
            3 => Ok(Self::OperationalQuality),
            _ => Err("unknown archive omission kind".into()),
        }
    }
}
impl ArchiveOmissionReason {
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::NoRecorder => 1,
            Self::NoOwner => 2,
            Self::IngressLoss => 3,
            Self::StaleSourceSettings => 4,
            Self::RecordingDisabled => 5,
            Self::MetadataLoss => 6,
        }
    }
    pub fn from_code(code: u8) -> Result<Self, String> {
        match code {
            1 => Ok(Self::NoRecorder),
            2 => Ok(Self::NoOwner),
            3 => Ok(Self::IngressLoss),
            4 => Ok(Self::StaleSourceSettings),
            5 => Ok(Self::RecordingDisabled),
            6 => Ok(Self::MetadataLoss),
            _ => Err("unknown archive omission reason".into()),
        }
    }
}

pub(super) fn validate(
    row: ArchiveOmissionRecord,
    settings: &SharedSettingsSnapshot,
) -> Result<(), String> {
    if let Some(id) = row.original {
        ProviderSampleIdentity::new(
            id.source,
            id.provider_sequence,
            id.event_time_us,
            id.receive_time_us,
        )
        .map_err(|_| "noncausal archive original sample")?;
    }
    let valid_kind = match row.kind {
        ArchiveOmissionKind::ProviderRows => row.omitted_rows > 0 && row.original.is_some(),
        ArchiveOmissionKind::StateTransitions => {
            row.omitted_rows == 0 && row.omitted_transitions > 0
        }
        ArchiveOmissionKind::OperationalQuality => {
            row.omitted_rows == 0 && row.omitted_transitions == 0
        }
    };
    let mismatch = row.original.is_some_and(|id| {
        id.source.settings_revision != settings.revision()
            || id.source.settings_fingerprint != settings.fingerprint()
    });
    if !valid_kind
        || row.observed_at_us == 0
        || mismatch != (row.reason == ArchiveOmissionReason::StaleSourceSettings)
        || row.reason == ArchiveOmissionReason::RecordingDisabled
            && row.kind != ArchiveOmissionKind::OperationalQuality
        || matches!(
            row.reason,
            ArchiveOmissionReason::NoOwner | ArchiveOmissionReason::IngressLoss
        ) && row.omitted_transitions != 0
    {
        return Err("invalid archive omission semantics".into());
    }
    Ok(())
}

pub(super) fn header(
    settings: &SharedSettingsSnapshot,
    scope: ArchiveScopeId,
    cohort: u64,
) -> Vec<u8> {
    let mut bytes = b"V2ARC001".to_vec();
    for value in [
        scope.nonce,
        scope.epoch,
        cohort,
        settings.revision(),
        settings.fingerprint(),
    ] {
        bytes.extend(value.to_le_bytes());
    }
    bytes
}

pub(super) fn encode(
    sequence: u64,
    row: ArchiveOmissionRecord,
    settings: &SharedSettingsSnapshot,
) -> Result<Vec<u8>, String> {
    validate(row, settings)?;
    let mut bytes = Vec::with_capacity(128);
    bytes.extend(sequence.to_le_bytes());
    bytes.extend(row.family.code().to_le_bytes());
    bytes.extend([row.kind.code(), row.reason.code()]);
    for value in [
        row.omitted_rows,
        row.omitted_transitions,
        row.observed_at_us,
    ] {
        bytes.extend(value.to_le_bytes());
    }
    bytes.push(u8::from(row.original.is_some()));
    if let Some(id) = row.original {
        let source = id.source;
        for code in [
            source.venue.code(),
            source.market_family.code(),
            source.route.code(),
            source.provenance.code(),
        ] {
            bytes.extend(code.to_le_bytes());
        }
        bytes.push(source.pair.as_str().len() as u8);
        bytes.extend(source.pair.as_str().as_bytes());
        for value in [
            source.source_generation,
            source.settings_revision,
            source.settings_fingerprint,
            id.provider_sequence,
            id.event_time_us,
            id.receive_time_us,
        ] {
            bytes.extend(value.to_le_bytes());
        }
    }
    if bytes.len() > MAX_FRAME {
        return Err("archive frame exceeds 16 KiB".into());
    }
    Ok(bytes)
}

pub(super) fn decode(
    bytes: &[u8],
    settings: &SharedSettingsSnapshot,
) -> Result<(u64, ArchiveOmissionRecord), String> {
    if bytes.len() > MAX_FRAME {
        return Err("archive frame exceeds 16 KiB".into());
    }
    let mut c = RecordCursor::new(bytes);
    let sequence = c.u64()?;
    let family = ObservationFamily::from_code(c.u16()?).map_err(|_| "unknown archive family")?;
    let kind = ArchiveOmissionKind::from_code(c.u8()?)?;
    let reason = ArchiveOmissionReason::from_code(c.u8()?)?;
    let (omitted_rows, omitted_transitions, observed_at_us) = (c.u64()?, c.u64()?, c.u64()?);
    let original = if c.boolean()? {
        let venue = VenueId::from_code(c.u16()?).map_err(|_| "unknown archive venue")?;
        let market_family =
            MarketFamily::from_code(c.u16()?).map_err(|_| "unknown archive market")?;
        let route = SourceRoute::from_code(c.u16()?).map_err(|_| "unknown archive route")?;
        let provenance =
            IdentityProvenance::from_code(c.u16()?).map_err(|_| "unknown archive provenance")?;
        let pair = PairIdentity::new(c.text()?).map_err(|_| "invalid archive pair")?;
        Some(ProviderSampleIdentity {
            source: SourceIdentity::new(
                venue,
                market_family,
                pair,
                route,
                provenance,
                c.u64()?,
                c.u64()?,
                c.u64()?,
            ),
            provider_sequence: c.u64()?,
            event_time_us: c.u64()?,
            receive_time_us: c.u64()?,
        })
    } else {
        None
    };
    if c.remaining() != 0 {
        return Err("extra archive frame bytes".into());
    }
    let row = ArchiveOmissionRecord {
        family,
        original,
        kind,
        reason,
        omitted_rows,
        omitted_transitions,
        observed_at_us,
    };
    validate(row, settings)?;
    Ok((sequence, row))
}
