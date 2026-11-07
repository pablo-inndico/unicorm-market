//! Mechanical copy of frozen rpi_executed/exact_sum.rs (2d8a8d8a...), with quote units.
//! No algorithm change; theory/liquidation-observed-snapshots.md records provenance.
use v2_runtime_core::QuoteAmount;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct ExactAmount {
    pub(super) words: [u64; 34],
}
impl Default for ExactAmount {
    fn default() -> Self {
        Self { words: [0; 34] }
    }
}
impl ExactAmount {
    /// Rejection leaves every word intact, including a carry beyond fixed storage.
    pub(super) fn checked_add(&mut self, value: QuoteAmount) -> bool {
        let Some((mantissa, shift)) = operand(value) else {
            return false;
        };
        if self.update(mantissa, shift, false) {
            self.update(mantissa, shift, true);
            return false;
        }
        true
    }
    /// An impossible borrow is rolled back without clamping.
    pub(super) fn checked_remove(&mut self, value: QuoteAmount) -> bool {
        let Some((mantissa, shift)) = operand(value) else {
            return false;
        };
        if self.update(mantissa, shift, true) {
            self.update(mantissa, shift, false);
            return false;
        }
        true
    }
    /// Round the exact aggregate to binary64, nearest with ties even.
    pub(super) fn rounded(&self) -> Option<QuoteAmount> {
        let Some(index) = self.words.iter().rposition(|word| *word != 0) else {
            return Some(0.0);
        };
        let mut highest = index * 64 + 63 - self.words[index].leading_zeros() as usize;
        if highest < 52 {
            return Some(f64::from_bits(self.words[0]));
        }
        if highest > 2097 {
            return None;
        }
        let shift = highest - 52;
        let index = shift / 64;
        let offset = shift % 64;
        let mut significand = self.words[index] >> offset;
        if offset != 0 {
            significand |= self.words[index + 1] << (64 - offset);
        }
        if shift != 0 {
            let guard = shift - 1;
            let halfway = self.words[guard / 64] & (1 << (guard % 64)) != 0;
            let sticky = self.words[..guard / 64].iter().any(|word| *word != 0)
                || self.words[guard / 64] & ((1 << (guard % 64)) - 1) != 0;
            if halfway && (sticky || significand & 1 != 0) {
                significand += 1;
                if significand == 1 << 53 {
                    significand >>= 1;
                    highest += 1;
                }
            }
        }
        let exponent = highest - 51;
        (exponent < 2047)
            .then(|| f64::from_bits((exponent as u64) << 52 | significand & ((1 << 52) - 1)))
    }
    /// Modular operation on a two-word operand, with bounded carry propagation.
    fn update(&mut self, mantissa: u64, shift: usize, subtract: bool) -> bool {
        let first = shift / 64;
        let offset = shift % 64;
        let mut carry = false;
        for index in first..34 {
            let part = match index - first {
                0 => mantissa << offset,
                1 if offset != 0 => mantissa >> (64 - offset),
                _ => 0,
            };
            let (word, first_carry) = if subtract {
                self.words[index].overflowing_sub(part)
            } else {
                self.words[index].overflowing_add(part)
            };
            let (word, second_carry) = if subtract {
                word.overflowing_sub(u64::from(carry))
            } else {
                word.overflowing_add(u64::from(carry))
            };
            self.words[index] = word;
            carry = first_carry || second_carry;
            if index > first && !carry {
                return false;
            }
        }
        carry
    }
}

fn operand(value: QuoteAmount) -> Option<(u64, usize)> {
    if !value.is_finite() || value < 0.0 {
        return None;
    }
    let bits = value.to_bits();
    let exponent = ((bits >> 52) & 0x7ff) as usize;
    let mantissa = bits & ((1 << 52) - 1) | if exponent == 0 { 0 } else { 1 << 52 };
    Some((mantissa, exponent.saturating_sub(1)))
}

#[cfg(test)]
#[path = "exact_sum_spec.rs"]
mod spec;
