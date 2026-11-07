//! Closed schema1 state bytes; no origin, cursor, durability or replay authority.
use super::ShellStateError;
use v2_runtime_core::SharedSettingsSnapshot;
mod identity;
mod metrics;
mod open_interest;
mod reference;
mod scalars;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::observation_pipeline) enum CodecError {
    Bounds,
    Trailing,
    Settings,
    Invalid(&'static str),
    Shell(ShellStateError),
}
impl From<ShellStateError> for CodecError {
    fn from(value: ShellStateError) -> Self {
        Self::Shell(value)
    }
}
impl std::fmt::Display for CodecError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "state codec: {self:?}")
    }
}
impl std::error::Error for CodecError {}
pub(in crate::observation_pipeline) type Result<T> = std::result::Result<T, CodecError>;

pub(in crate::observation_pipeline) trait Wire: Sized {
    const MAX_BYTES: usize;
    fn put(&self, output: &mut Encoder<'_>) -> Result<()>;
    fn get(input: &mut Decoder<'_>) -> Result<Self>;
}

pub(in crate::observation_pipeline) struct Encoder<'a> {
    bytes: &'a mut [u8],
    offset: usize,
    settings: &'a SharedSettingsSnapshot,
}
impl Encoder<'_> {
    fn push(&mut self, bytes: &[u8]) -> Result<()> {
        let end = self
            .offset
            .checked_add(bytes.len())
            .filter(|n| *n <= self.bytes.len())
            .ok_or(CodecError::Bounds)?;
        self.bytes[self.offset..end].copy_from_slice(bytes);
        self.offset = end;
        Ok(())
    }
}
pub(in crate::observation_pipeline) struct Decoder<'a> {
    bytes: &'a [u8],
    offset: usize,
    settings: &'a SharedSettingsSnapshot,
}
impl<'a> Decoder<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let end = self
            .offset
            .checked_add(count)
            .filter(|n| *n <= self.bytes.len())
            .ok_or(CodecError::Bounds)?;
        let bytes = &self.bytes[self.offset..end];
        self.offset = end;
        Ok(bytes)
    }
}

/// Cold encoding request: complete actual state and full immutable Settings.
pub(in crate::observation_pipeline) struct EncodeRequest<'a, T> {
    pub state: &'a T,
    pub settings: &'a SharedSettingsSnapshot,
    pub cut: u64,
    pub buffer: &'a mut [u8],
}
/// Cold decoding request; supplied Settings need independent registry authority.
pub(in crate::observation_pipeline) struct DecodeRequest<'a> {
    pub bytes: &'a [u8],
    pub settings: &'a SharedSettingsSnapshot,
    pub cut: u64,
}
pub(in crate::observation_pipeline) fn put<T: Wire>(
    request: EncodeRequest<'_, T>,
) -> Result<usize> {
    if T::MAX_BYTES > v2_market_dataset::continuation::CandidateWriter::MAX_STATE_PAYLOAD_BYTES
        || request.buffer.len() < T::MAX_BYTES
    {
        return Err(CodecError::Bounds);
    }
    let mut output = Encoder {
        bytes: &mut request.buffer[..T::MAX_BYTES],
        offset: 0,
        settings: request.settings,
    };
    request.state.put(&mut output)?;
    Ok(output.offset)
}
pub(in crate::observation_pipeline) fn get<T: Wire>(request: &DecodeRequest<'_>) -> Result<T> {
    if request.bytes.len() > T::MAX_BYTES
        || T::MAX_BYTES > v2_market_dataset::continuation::CandidateWriter::MAX_STATE_PAYLOAD_BYTES
    {
        return Err(CodecError::Bounds);
    }
    let mut input = Decoder {
        bytes: request.bytes,
        offset: 0,
        settings: request.settings,
    };
    let state = T::get(&mut input)?;
    if input.offset != input.bytes.len() {
        return Err(CodecError::Trailing);
    }
    Ok(state)
}

// An actual field addition or type change MUST fail compilation. No '..'.
macro_rules! record {
    ($ty:ty { $($field:ident: $ft:ty),* $(,)? }) => {
        impl $crate::observation_pipeline::shell_state::codec::Wire for $ty {
            const MAX_BYTES: usize = 0 $(+ <$ft as $crate::observation_pipeline::shell_state::codec::Wire>::MAX_BYTES)*;
            fn put(&self, output: &mut $crate::observation_pipeline::shell_state::codec::Encoder<'_>) -> $crate::observation_pipeline::shell_state::codec::Result<()> {
                let Self { $($field),* } = self;
                $(let value: &$ft = $field; $crate::observation_pipeline::shell_state::codec::Wire::put(value, output)?;)*
                Ok(())
            }
            fn get(input: &mut $crate::observation_pipeline::shell_state::codec::Decoder<'_>) -> $crate::observation_pipeline::shell_state::codec::Result<Self> {
                Ok(Self { $($field: <$ft as $crate::observation_pipeline::shell_state::codec::Wire>::get(input)?),* })
            }
        }
    };
}
pub(in crate::observation_pipeline) use record;
#[cfg(test)]
mod spec;
