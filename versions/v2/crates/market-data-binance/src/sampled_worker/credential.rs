//! Process-only secret snapshot. No Settings, serialization or raw-value getter.
use reqwest::{RequestBuilder, header::HeaderValue};
use std::sync::Arc;

const MAXIMUM_KEY_BYTES: usize = 4096;
/// Opaque process-only header capability; Debug is redacted and no secret getter exists.
#[derive(Clone)]
pub struct Credential(Arc<Material>);
struct Material {
    header: HeaderValue,
    rotation_generation: u64,
    #[cfg(test)]
    destination: Option<std::net::SocketAddr>,
}
/// Static refusal; caller-supplied secret material never enters the error.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CredentialError {
    Missing,
    Invalid,
    TooLarge,
    InvalidGeneration,
}
impl std::fmt::Display for CredentialError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Missing => "market-data credential unavailable",
            Self::Invalid => "invalid market-data credential",
            Self::TooLarge => "market-data credential exceeds byte limit",
            Self::InvalidGeneration => "invalid credential rotation generation",
        })
    }
}
impl std::error::Error for CredentialError {}
impl std::fmt::Debug for Credential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credential")
            .field("material", &"REDACTED")
            .field("rotation_generation", &self.rotation_generation())
            .finish()
    }
}
impl Credential {
    /// Creates immutable material; generation is opaque and never key-derived.
    pub fn new(value: &str, rotation_generation: u64) -> Result<Self, CredentialError> {
        if rotation_generation == 0 {
            return Err(CredentialError::InvalidGeneration);
        }
        if value.is_empty() {
            return Err(CredentialError::Missing);
        }
        if value.len() > MAXIMUM_KEY_BYTES {
            return Err(CredentialError::TooLarge);
        }
        if !value.bytes().all(|b| (33..=126).contains(&b)) {
            return Err(CredentialError::Invalid);
        }
        let mut header =
            HeaderValue::from_bytes(value.as_bytes()).map_err(|_| CredentialError::Invalid)?;
        header.set_sensitive(true);
        Ok(Self(Arc::new(Material {
            header,
            rotation_generation,
            #[cfg(test)]
            destination: None,
        })))
    }
    /// Returns the opaque rotation identifier, never a key-derived fingerprint.
    pub fn rotation_generation(&self) -> u64 {
        self.0.rotation_generation
    }
    pub(super) fn apply(&self, request: RequestBuilder) -> RequestBuilder {
        request.header("X-MBX-APIKEY", self.0.header.clone())
    }
    /// Additional bounded literal-echo defense; not universal redaction.
    pub(super) fn contains_secret(&self, text: &str) -> bool {
        text.contains(self.0.header.to_str().expect("validated ASCII header"))
    }
    #[cfg(test)]
    pub(crate) fn for_loopback_test(
        value: &str,
        generation: u64,
        destination: std::net::SocketAddr,
    ) -> Result<Self, CredentialError> {
        if !destination.ip().is_loopback() || destination.port() == 0 {
            return Err(CredentialError::Invalid);
        }
        let mut value = Self::new(value, generation)?;
        Arc::get_mut(&mut value.0).unwrap().destination = Some(destination);
        Ok(value)
    }
    #[cfg(test)]
    pub(super) fn test_destination(&self) -> Option<std::net::SocketAddr> {
        self.0.destination
    }
}
#[cfg(test)]
mod spec {
    use super::*;
    const CANARY: &str = "synthetic-f2-private-header-canary";
    #[test]
    fn immutable_material_is_sensitive_and_debug_is_redacted() {
        let value = Credential::new(CANARY, 7).unwrap();
        let cloned = value.clone();
        assert!(Arc::ptr_eq(&value.0, &cloned.0));
        assert!(value.0.header.is_sensitive());
        assert_eq!(cloned.rotation_generation(), 7);
        assert!(!format!("{value:?}/{cloned:?}").contains(CANARY));
    }
    #[test]
    fn invalid_material_has_only_static_errors() {
        for (value, generation, expected) in [
            (String::new(), 1, CredentialError::Missing),
            (format!("{CANARY}\r\n"), 1, CredentialError::Invalid),
            (format!("{CANARY} "), 1, CredentialError::Invalid),
            ("x".repeat(4097), 1, CredentialError::TooLarge),
            (CANARY.into(), 0, CredentialError::InvalidGeneration),
        ] {
            let error = Credential::new(&value, generation).unwrap_err();
            assert_eq!(error, expected);
            assert!(!format!("{error:?}/{error}").contains(CANARY));
        }
    }
    #[test]
    fn literal_echo_defense_is_explicitly_not_universal_redaction() {
        let value = Credential::new(CANARY, 1).unwrap();
        assert!(value.contains_secret(&format!("{{\"echo\":\"{CANARY}\"}}")));
        let escaped = CANARY
            .bytes()
            .map(|b| format!("\\u{b:04x}"))
            .collect::<String>();
        assert!(!value.contains_secret(&escaped));
        assert!(!format!("{value:?}").contains(CANARY));
    }
}
