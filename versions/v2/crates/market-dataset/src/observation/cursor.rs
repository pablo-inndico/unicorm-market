pub(super) struct RecordCursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> RecordCursor<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    pub(super) fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.offset)
    }

    pub(super) fn take(&mut self, length: usize) -> Result<&'a [u8], String> {
        let end = self
            .offset
            .checked_add(length)
            .ok_or("observation length overflow")?;
        let value = self
            .bytes
            .get(self.offset..end)
            .ok_or("truncated observation record")?;
        self.offset = end;
        Ok(value)
    }

    pub(super) fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    pub(super) fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }

    pub(super) fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    pub(super) fn u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    pub(super) fn f64(&mut self) -> Result<f64, String> {
        let value = f64::from_bits(self.u64()?);
        value
            .is_finite()
            .then_some(value)
            .ok_or_else(|| "non-finite observation value".to_owned())
    }

    pub(super) fn text(&mut self) -> Result<&'a str, String> {
        let length = usize::from(self.u8()?);
        std::str::from_utf8(self.take(length)?).map_err(|_| "invalid observation text".to_owned())
    }

    pub(super) fn boolean(&mut self) -> Result<bool, String> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err("invalid observation boolean".to_owned()),
        }
    }

    pub(super) fn side(&mut self) -> Result<v2_market_observation::TradeSide, String> {
        match self.u8()? {
            1 => Ok(v2_market_observation::TradeSide::Buy),
            2 => Ok(v2_market_observation::TradeSide::Sell),
            _ => Err("invalid trade side".to_owned()),
        }
    }

    pub(super) fn option_u64(&mut self) -> Result<Option<u64>, String> {
        let present = self.boolean()?;
        let value = self.u64()?;
        Ok(present.then_some(value))
    }

    pub(super) fn option_f64(&mut self) -> Result<Option<f64>, String> {
        let present = self.boolean()?;
        let value = self.f64()?;
        Ok(present.then_some(value))
    }
}
