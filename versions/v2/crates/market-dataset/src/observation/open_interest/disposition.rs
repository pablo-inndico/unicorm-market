use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u16)]
pub enum HistoricalOpenInterestDispositionKind {
    ExactDuplicate = 1,
    ChangedTuple = 2,
    TemporalRegression = 3,
    SettingsMismatch = 4,
}

impl HistoricalOpenInterestDispositionKind {
    pub(crate) const COUNT: usize = 4;

    pub(crate) const fn from_code(code: u16) -> Option<Self> {
        match code {
            1 => Some(Self::ExactDuplicate),
            2 => Some(Self::ChangedTuple),
            3 => Some(Self::TemporalRegression),
            4 => Some(Self::SettingsMismatch),
            _ => None,
        }
    }

    pub(crate) const fn index(self) -> usize {
        self as usize - 1
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HistoricalOpenInterestDisposition {
    pub schema_version: u32,
    pub kind_code: u16,
    pub pair: String,
    pub period: String,
    pub period_end_us: u64,
    pub open_interest_bits: u64,
    pub provider_value_bits: u64,
    pub source_generation: u64,
    pub request_sequence: u64,
    pub source_revision: u64,
    pub source_fingerprint: u64,
    pub receive_time_us: u64,
}

impl HistoricalOpenInterestDisposition {
    pub(crate) fn validate(&self) -> Result<HistoricalOpenInterestDispositionKind, String> {
        let kind = HistoricalOpenInterestDispositionKind::from_code(self.kind_code)
            .ok_or_else(|| "unknown historical OI disposition kind".to_owned())?;
        if self.schema_version != 1
            || self.pair.is_empty()
            || self.period != "5m"
            || self.period_end_us == 0
            || self.source_generation == 0
            || self.request_sequence == 0
            || self.source_revision == 0
            || self.receive_time_us == 0
        {
            return Err("invalid historical OI disposition".to_owned());
        }
        Ok(kind)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HistoricalDispositionAdmission {
    Recorded,
    Overflowed,
    Unavailable,
}
