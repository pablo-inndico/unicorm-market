use super::super::{
    BookDepth, BookGapPolicy, DisagreementPolicy, KillSwitch, MissingDataPolicy, SettingsError,
};

pub(super) fn enum_value<T>(value: &str, zero: T, one: T) -> Result<T, SettingsError> {
    match value {
        "0" => Ok(zero),
        "1" => Ok(one),
        _ => Err(SettingsError::CorruptRecord),
    }
}

pub(super) fn narrow<T: TryFrom<u64>>(value: u64) -> Result<T, SettingsError> {
    value.try_into().map_err(|_| SettingsError::CorruptRecord)
}

pub(super) fn kill_switch(value: &str) -> Result<KillSwitch, SettingsError> {
    match value {
        "0" => Ok(KillSwitch::Armed),
        "1" => Ok(KillSwitch::BlockEntries),
        "2" => Ok(KillSwitch::ExitOnly),
        "3" => Ok(KillSwitch::HaltAll),
        _ => Err(SettingsError::CorruptRecord),
    }
}

pub(super) fn book_depth(value: &str) -> Result<BookDepth, SettingsError> {
    match value {
        "1" => Ok(BookDepth::L1),
        "5" => Ok(BookDepth::L5),
        "10" => Ok(BookDepth::L10),
        "20" => Ok(BookDepth::L20),
        "50" => Ok(BookDepth::L50),
        "100" => Ok(BookDepth::L100),
        "500" => Ok(BookDepth::L500),
        "1000" => Ok(BookDepth::L1000),
        _ => Err(SettingsError::CorruptRecord),
    }
}

pub(super) fn missing_policy(value: &str) -> Result<MissingDataPolicy, SettingsError> {
    match value {
        "0" => Ok(MissingDataPolicy::Degrade),
        "1" => Ok(MissingDataPolicy::Unavailable),
        "2" => Ok(MissingDataPolicy::BlockEntry),
        _ => Err(SettingsError::CorruptRecord),
    }
}

pub(super) fn disagreement_policy(value: &str) -> Result<DisagreementPolicy, SettingsError> {
    match value {
        "0" => Ok(DisagreementPolicy::PreserveConflict),
        "1" => Ok(DisagreementPolicy::ReduceConfidence),
        "2" => Ok(DisagreementPolicy::BlockEntry),
        _ => Err(SettingsError::CorruptRecord),
    }
}

pub(super) fn gap_policy(value: &str) -> Result<BookGapPolicy, SettingsError> {
    enum_value(
        value,
        BookGapPolicy::RecoverAndInvalidate,
        BookGapPolicy::BlockEntry,
    )
}
