use std::net::{IpAddr, SocketAddr};

use hickory_resolver::Resolver;

#[cfg(test)]
use super::diagnostic_spec as diag;
use super::{SampledFailure, SampledFailureKind};

#[cfg(test)]
#[path = "resolver_spec.rs"]
mod spec;

fn numeric_address(host: &str, port: u16) -> Option<SocketAddr> {
    host.parse::<IpAddr>()
        .ok()
        .map(|ip| SocketAddr::new(ip, port))
}

pub(super) async fn resolve_one(
    host: &str,
    port: u16,
    generation: u64,
) -> Result<SocketAddr, SampledFailure> {
    let host = host.trim_end_matches('.').to_owned();
    if let Some(address) = numeric_address(&host, port) {
        #[cfg(test)]
        diag::resolver_route(diag::ResolverRoute::Numeric);
        return Ok(address);
    }
    #[cfg(test)]
    spec::constructor_entered();
    #[cfg(test)]
    diag::resolver_route(diag::ResolverRoute::Configured);
    #[cfg(test)]
    diag::note(diag::Phase::ResolverBuilderBegin);
    let builder = Resolver::builder_tokio().map_err(|error| {
        #[cfg(test)]
        diag::returned_error(diag::Phase::ResolverBuilderEnd, &error);
        dns(format!("resolver configuration failed: {error}"))
    })?;
    #[cfg(test)]
    diag::note(diag::Phase::ResolverBuilderEnd);
    #[cfg(test)]
    diag::note(diag::Phase::ResolverBuildBegin);
    let resolver = builder.build().map_err(|error| {
        #[cfg(test)]
        diag::returned_error(diag::Phase::ResolverBuildEnd, &error);
        dns(format!("resolver creation failed: {error}"))
    })?;
    #[cfg(test)]
    diag::note(diag::Phase::ResolverBuildEnd);
    #[cfg(test)]
    diag::note(diag::Phase::LookupBegin);
    let lookup = resolver.lookup_ip(host).await.map_err(|error| {
        #[cfg(test)]
        diag::returned_error(diag::Phase::LookupEnd, &error);
        dns(format!("DNS lookup failed: {error}"))
    })?;
    #[cfg(test)]
    diag::note(diag::Phase::LookupEnd);
    let addresses = lookup
        .iter()
        .map(|address| SocketAddr::new(address, port))
        .collect::<Vec<_>>();
    select_generation_address(&addresses, generation)
        .ok_or_else(|| dns("DNS lookup returned no address"))
}

pub(crate) fn select_generation_address(
    addresses: &[SocketAddr],
    generation: u64,
) -> Option<SocketAddr> {
    let mut unique = addresses.to_vec();
    unique.sort_unstable_by_key(|address| address_key(*address));
    unique.dedup();
    let length = u64::try_from(unique.len()).ok()?;
    if length == 0 {
        return None;
    }
    unique.get((generation % length) as usize).copied()
}

fn address_key(address: SocketAddr) -> (u8, [u8; 16], u16) {
    match address.ip() {
        IpAddr::V4(ip) => {
            let mut bytes = [0_u8; 16];
            bytes[12..].copy_from_slice(&ip.octets());
            (4, bytes, address.port())
        }
        IpAddr::V6(ip) => (6, ip.octets(), address.port()),
    }
}

fn dns(message: impl Into<String>) -> SampledFailure {
    SampledFailure::new(SampledFailureKind::Dns, message)
}
