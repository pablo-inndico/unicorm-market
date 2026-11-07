use super::*;
use std::sync::Arc;

macro_rules! integer {
    ($($ty:ty),+) => { $(impl Wire for $ty {
        const MAX_BYTES: usize = std::mem::size_of::<Self>();
        fn put(&self, out: &mut Encoder<'_>) -> Result<()> { out.push(&self.to_le_bytes()) }
        fn get(input: &mut Decoder<'_>) -> Result<Self> {
            Ok(Self::from_le_bytes(input.take(Self::MAX_BYTES)?.try_into().map_err(|_| CodecError::Bounds)?))
        }
    })+ };
}
integer!(u8, u16, u32, u64);
impl Wire for usize {
    const MAX_BYTES: usize = 8;
    fn put(&self, out: &mut Encoder<'_>) -> Result<()> {
        u64::try_from(*self)
            .map_err(|_| CodecError::Bounds)?
            .put(out)
    }
    fn get(input: &mut Decoder<'_>) -> Result<Self> {
        Self::try_from(u64::get(input)?).map_err(|_| CodecError::Bounds)
    }
}
impl Wire for f64 {
    const MAX_BYTES: usize = 8;
    fn put(&self, out: &mut Encoder<'_>) -> Result<()> {
        self.to_bits().put(out)
    }
    fn get(input: &mut Decoder<'_>) -> Result<Self> {
        Ok(Self::from_bits(u64::get(input)?))
    }
}
impl Wire for bool {
    const MAX_BYTES: usize = 1;
    fn put(&self, out: &mut Encoder<'_>) -> Result<()> {
        u8::from(*self).put(out)
    }
    fn get(input: &mut Decoder<'_>) -> Result<Self> {
        match u8::get(input)? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(CodecError::Invalid("bool")),
        }
    }
}
impl<T: Wire> Wire for Option<T> {
    const MAX_BYTES: usize = 1 + T::MAX_BYTES;
    fn put(&self, out: &mut Encoder<'_>) -> Result<()> {
        self.is_some().put(out)?;
        if let Some(value) = self {
            value.put(out)?;
        }
        Ok(())
    }
    fn get(input: &mut Decoder<'_>) -> Result<Self> {
        if bool::get(input)? {
            Ok(Some(T::get(input)?))
        } else {
            Ok(None)
        }
    }
}
impl<T: Wire, const N: usize> Wire for [T; N] {
    const MAX_BYTES: usize = N * T::MAX_BYTES;
    fn put(&self, out: &mut Encoder<'_>) -> Result<()> {
        for value in self {
            value.put(out)?;
        }
        Ok(())
    }
    fn get(input: &mut Decoder<'_>) -> Result<Self> {
        let staged: [Result<T>; N] = std::array::from_fn(|_| T::get(input));
        if let Some(error) = staged
            .iter()
            .find_map(|value| value.as_ref().err())
            .copied()
        {
            return Err(error);
        }
        Ok(staged.map(|value| value.expect("every fixed slot was checked")))
    }
}
impl<A: Wire, B: Wire> Wire for (A, B) {
    const MAX_BYTES: usize = A::MAX_BYTES + B::MAX_BYTES;
    fn put(&self, out: &mut Encoder<'_>) -> Result<()> {
        self.0.put(out)?;
        self.1.put(out)
    }
    fn get(input: &mut Decoder<'_>) -> Result<Self> {
        Ok((A::get(input)?, B::get(input)?))
    }
}
impl Wire for SharedSettingsSnapshot {
    const MAX_BYTES: usize = 20;
    fn put(&self, out: &mut Encoder<'_>) -> Result<()> {
        if !Arc::ptr_eq(self, out.settings) {
            return Err(CodecError::Settings);
        }
        self.schema_version().put(out)?;
        self.revision().put(out)?;
        self.fingerprint().put(out)
    }
    fn get(input: &mut Decoder<'_>) -> Result<Self> {
        let reference = (u32::get(input)?, u64::get(input)?, u64::get(input)?);
        if reference
            != (
                input.settings.schema_version(),
                input.settings.revision(),
                input.settings.fingerprint(),
            )
        {
            return Err(CodecError::Settings);
        }
        Ok(input.settings.clone())
    }
}
