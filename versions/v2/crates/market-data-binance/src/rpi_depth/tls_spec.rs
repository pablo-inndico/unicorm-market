use super::*;
use std::sync::Arc;

#[test]
fn rpi_connector_selects_rustls_and_reuses_the_same_configuration() {
    let Connector::Rustls(first) = connector().expect("configured RPI connector") else {
        panic!("RPI must explicitly select Rustls");
    };
    let Connector::Rustls(second) = connector().unwrap() else {
        panic!("RPI must not revert to the implicit native connector");
    };
    assert!(
        Arc::ptr_eq(&first, &second),
        "do not rebuild roots per connection"
    );
}

#[test]
fn configuration_keeps_sni_and_never_supplies_a_client_identity() {
    let config = build_config(RootCertStore::empty()).expect("fixed TLS builder");
    assert!(config.enable_sni, "hostname-bound connections require SNI");
    assert!(!config.client_auth_cert_resolver.has_certs());
    assert!(
        config.alpn_protocols.is_empty(),
        "preserve the HTTP/1 WebSocket path"
    );
}
