//! Fixed RPI TLS policy; normal implicit Tungstenite connections stay native TLS.
use super::contract::{RpiDepthError, RpiDepthErrorCode};
use rustls::{ClientConfig, RootCertStore};
use std::sync::{Arc, OnceLock};
use tungstenite::Connector;

pub(super) fn connector() -> Result<Connector, RpiDepthError> {
    static CONFIG: OnceLock<Result<Arc<ClientConfig>, RpiDepthError>> = OnceLock::new();
    let config = CONFIG.get_or_init(|| {
        let mut roots = RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        build_config(roots).map(Arc::new)
    });
    config.clone().map(Connector::Rustls)
}
fn build_config(roots: RootCertStore) -> Result<ClientConfig, RpiDepthError> {
    // Select ring locally; do not install or replace a process-global provider.
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let builder = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|_| {
            RpiDepthError::new(
                RpiDepthErrorCode::Transport,
                "RPI TLS protocol policy unavailable",
            )
        })?;
    Ok(builder.with_root_certificates(roots).with_no_client_auth())
}

#[cfg(test)]
#[path = "tls_fixture.rs"]
mod fixture;
#[cfg(test)]
#[path = "tls_native_spec.rs"]
mod native_spec;
#[cfg(test)]
#[path = "tls_spec.rs"]
mod spec;
