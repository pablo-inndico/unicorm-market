use super::*;
use v2_market_dataset::BaseCaptureRunId;
use v2_market_observation::*;
use v2_runtime_core::MeasurementUnit;

// Schema1 vocabulary is frozen even if an upstream enum gains a new value.
macro_rules! codes {
    ($width:ty; $($ty:ty => [$($code:literal),*]),* $(,)?) => { $(impl Wire for $ty {
        const MAX_BYTES: usize = <$width as Wire>::MAX_BYTES;
        fn put(&self, out: &mut Encoder<'_>) -> Result<()> {
            let code: $width = self.code();
            if ![$($code),*].contains(&code) { return Err(CodecError::Invalid("schema1 enum")); }
            code.put(out)
        }
        fn get(input: &mut Decoder<'_>) -> Result<Self> {
            let code = <$width>::get(input)?;
            if ![$($code),*].contains(&code) { return Err(CodecError::Invalid("schema1 enum")); }
            Self::from_code(code).map_err(|_| CodecError::Invalid("enum"))
        }
    })* };
}
codes!(u16;
    VenueId => [1], MarketFamily => [1,2,3], IdentityProvenance => [1,2,3],
    SourceRoute => [1,2,3,4,5,6,7,8,9,10,11,12,13],
    ObservationFamily => [1,2,3,4,5,6,7,8,9,10,11,12],
    LimitationCode => [1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31],
    MetricId => [1,2,3,4,5,6,7,8,9,10,11], FormulaId => [1,2,3,4,5,6,7,8,9,10,11],
);
codes!(u8;
    ObservationAvailability => [1,2,3,4,5], BasisContractType => [1],
    ProviderBasisPeriod => [1], ProviderBasisRecordKind => [1,2,3],
    HistoricalOpenInterestPeriod => [1], SampledSourceState => [1,2,3,4,5,6],
    SampledSourceReason => [0,1,2,3,4,5,6,7,8,9,10,11,12],
);
impl Wire for PairIdentity {
    const MAX_BYTES: usize = 25;
    fn put(&self, out: &mut Encoder<'_>) -> Result<()> {
        let b = self.as_str().as_bytes();
        if !(5..=24).contains(&b.len())
            || !b
                .iter()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        {
            return Err(CodecError::Invalid("schema1 pair"));
        }
        (b.len() as u8).put(out)?;
        out.push(b)
    }
    fn get(input: &mut Decoder<'_>) -> Result<Self> {
        let n = u8::get(input)? as usize;
        if !(5..=24).contains(&n) {
            return Err(CodecError::Invalid("pair length"));
        }
        let bytes = input.take(n)?;
        if !bytes
            .iter()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        {
            return Err(CodecError::Invalid("schema1 pair bytes"));
        }
        Self::new(std::str::from_utf8(bytes).map_err(|_| CodecError::Invalid("pair"))?)
            .map_err(|_| CodecError::Invalid("pair"))
    }
}
impl Wire for BaseCaptureRunId {
    const MAX_BYTES: usize = 130;
    fn put(&self, out: &mut Encoder<'_>) -> Result<()> {
        let b = self.as_str().as_bytes();
        if !(1..=128).contains(&b.len())
            || !b
                .iter()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        {
            return Err(CodecError::Invalid("schema1 capture"));
        }
        (b.len() as u16).put(out)?;
        out.push(b)
    }
    fn get(input: &mut Decoder<'_>) -> Result<Self> {
        let n = u16::get(input)? as usize;
        if !(1..=128).contains(&n) {
            return Err(CodecError::Invalid("capture length"));
        }
        let b = input.take(n)?;
        if !b
            .iter()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        {
            return Err(CodecError::Invalid("capture bytes"));
        }
        let s = std::str::from_utf8(b).map_err(|_| CodecError::Invalid("capture bytes"))?;
        Self::new(s.to_owned()).map_err(|_| CodecError::Invalid("capture"))
    }
}
impl Wire for LimitationSet {
    const MAX_BYTES: usize = 8;
    fn put(&self, out: &mut Encoder<'_>) -> Result<()> {
        let bits = self.iter().try_fold(0u64, |bits, code| {
            if code.code() > 31 {
                Err(CodecError::Invalid("schema1 limitation"))
            } else {
                Ok(bits | (1 << (code.code() - 1)))
            }
        })?;
        if Self::from_bits(bits) != *self {
            return Err(CodecError::Invalid("unknown limitation bits"));
        }
        bits.put(out)
    }
    fn get(input: &mut Decoder<'_>) -> Result<Self> {
        let bits = u64::get(input)?;
        if bits & !0x7fff_ffff != 0 {
            return Err(CodecError::Invalid("schema1 limitation bits"));
        }
        Ok(Self::from_bits(bits))
    }
}
const UNITS: [&str; 13] = [
    "unix_microseconds",
    "microseconds",
    "bps",
    "fraction",
    "ratio",
    "quote_per_base",
    "base",
    "quote",
    "events",
    "events_per_second",
    "quote_per_second",
    "count",
    "snapshots",
];
impl Wire for MeasurementUnit {
    const MAX_BYTES: usize = 18;
    fn put(&self, out: &mut Encoder<'_>) -> Result<()> {
        let s = self.code();
        if !UNITS.contains(&s) || s.len() > 17 {
            return Err(CodecError::Invalid("schema1 unit"));
        }
        (s.len() as u8).put(out)?;
        out.push(s.as_bytes())
    }
    fn get(input: &mut Decoder<'_>) -> Result<Self> {
        let n = u8::get(input)? as usize;
        if n > 17 {
            return Err(CodecError::Invalid("unit length"));
        }
        let s = std::str::from_utf8(input.take(n)?).map_err(|_| CodecError::Invalid("unit"))?;
        if !UNITS.contains(&s) {
            return Err(CodecError::Invalid("schema1 unit"));
        }
        Self::from_code(s).map_err(|_| CodecError::Invalid("unit"))
    }
}
impl Wire for TradeSide {
    const MAX_BYTES: usize = 1;
    fn put(&self, out: &mut Encoder<'_>) -> Result<()> {
        match self {
            Self::Buy => 1u8,
            Self::Sell => 2u8,
        }
        .put(out)
    }
    fn get(input: &mut Decoder<'_>) -> Result<Self> {
        match u8::get(input)? {
            1 => Ok(Self::Buy),
            2 => Ok(Self::Sell),
            _ => Err(CodecError::Invalid("trade side")),
        }
    }
}
record!(SourceIdentity {
    venue: VenueId,
    market_family: MarketFamily,
    pair: PairIdentity,
    route: SourceRoute,
    provenance: IdentityProvenance,
    source_generation: u64,
    settings_revision: u64,
    settings_fingerprint: u64
});
record!(ProviderSampleIdentity {
    source: SourceIdentity,
    provider_sequence: u64,
    event_time_us: u64,
    receive_time_us: u64
});
