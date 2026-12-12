//! Text form of the operation settings: `section.field = value` lines.
//! The rendered text is canonical, so its hash identifies the values.
use crate::{OperationCandidate, OperationSettingsError};

impl OperationCandidate {
    fn set(&mut self, key: &str, value: &str) -> Result<(), OperationSettingsError> {
        let unknown = || OperationSettingsError::UnknownKey(key.to_owned());
        let (prefix, field) = key.split_once('.').ok_or_else(unknown)?;
        macro_rules! route {
            ($($section:ident),*) => {
                $(if prefix == self.$section.prefix() {
                    self.$section.set(field, value)
                } else)* { None }
            };
        }
        let parsed = route!(
            ofi,
            sweep,
            depletion,
            context,
            barriers,
            cadence,
            calibration,
            warmup,
            control,
            supervision,
            passage,
            ratchet,
            extension,
            response,
            volatility,
            intake,
            execution, retention
        );
        let parsed = parsed.or_else(|| self.pieces.set(prefix, field, value));
        match parsed.or_else(|| self.direction.set(prefix, field, value)) {
            Some(true) => Ok(()),
            Some(false) => Err(OperationSettingsError::InvalidValue(key.to_owned())),
            None => Err(unknown()),
        }
    }
    /// The defaults with the keys of `text` replaced. Blank lines and `#`
    /// comments are skipped; an unknown, repeated or malformed entry is an
    /// error. The result is not validated yet.
    pub fn parse(text: &str) -> Result<Self, OperationSettingsError> {
        let mut candidate = Self::default();
        let mut seen: Vec<&str> = Vec::new();
        for (index, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let entry = line.split_once('=');
            let (key, value) = entry.ok_or(OperationSettingsError::Malformed(index + 1))?;
            let (key, value) = (key.trim(), value.trim());
            if seen.contains(&key) {
                return Err(OperationSettingsError::DuplicateKey(key.to_owned()));
            }
            seen.push(key);
            candidate.set(key, value)?;
        }
        Ok(candidate)
    }
    /// Every key with its value, one per line, in a fixed order.
    pub fn render(&self) -> String {
        let mut lines = Vec::new();
        self.ofi.render(&mut lines);
        self.sweep.render(&mut lines);
        self.depletion.render(&mut lines);
        self.context.render(&mut lines);
        self.barriers.render(&mut lines);
        self.cadence.render(&mut lines);
        self.calibration.render(&mut lines);
        self.warmup.render(&mut lines);
        self.control.render(&mut lines);
        self.supervision.render(&mut lines);
        self.passage.render(&mut lines);
        self.ratchet.render(&mut lines);
        self.extension.render(&mut lines);
        self.response.render(&mut lines);
        self.volatility.render(&mut lines);
        self.intake.render(&mut lines);
        self.execution.render(&mut lines);
        self.pieces.render(&mut lines);
        self.direction.render(&mut lines);
        if self.retention != crate::RetentionSettings::default() { self.retention.render(&mut lines); }
        lines.join("\n")
    }
    /// FNV-1a 64 of the rendered text: stable across builds and machines.
    pub fn fingerprint(&self) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in self.render().bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash
    }
}
