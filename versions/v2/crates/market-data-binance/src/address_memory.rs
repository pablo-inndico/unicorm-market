//! Last addresses each endpoint resolved to, for attempts made while DNS is silent.
//!
//! On 2026-12-10 the VPN resolver stopped answering for 29 minutes while the
//! tunnel itself kept carrying traffic. The depth route lost its stream, could
//! not resolve its host again, and a 112 h study ended at the 15 min outage
//! bound. A lookup that fails, stalls or returns nothing now reuses the last
//! answer for the same host and port. TLS still verifies the certificate
//! against the host name, so a stale address can only fail the attempt.
use std::{
    collections::HashMap,
    io,
    net::SocketAddr,
    sync::{
        Mutex, MutexGuard, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use super::{Failure, resolve_within};

/// Longest wait for a lookup when the endpoint already has a remembered
/// answer. A working resolver answers well inside it; a silent one must not
/// spend the whole establishment bound before the remembered address is tried.
const REMEMBERED_GRACE: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(crate) struct AddressMemory {
    known: Mutex<HashMap<(String, u16), Vec<SocketAddr>>>,
    reuses: AtomicU64,
}

impl AddressMemory {
    /// The memory shared by every route of this process.
    pub(crate) fn process() -> &'static Self {
        static MEMORY: OnceLock<AddressMemory> = OnceLock::new();
        MEMORY.get_or_init(Self::default)
    }

    /// Resolves within `timeout`, or within `REMEMBERED_GRACE` when an answer
    /// is already remembered. A fresh non-empty answer replaces the remembered
    /// one; any other outcome returns the remembered addresses, or the
    /// lookup's own outcome when this endpoint never resolved.
    pub(crate) fn lookup<F>(
        &self,
        host: &str,
        port: u16,
        timeout: Duration,
        resolve: F,
    ) -> Result<Vec<SocketAddr>, Failure>
    where
        F: FnOnce() -> io::Result<Vec<SocketAddr>> + Send + 'static,
    {
        let key = (host.to_ascii_lowercase(), port);
        let wait = if self.lock().contains_key(&key) {
            timeout.min(REMEMBERED_GRACE)
        } else {
            timeout
        };
        let outcome = resolve_within(wait, resolve);
        let mut known = self.lock();
        match outcome {
            Ok(addresses) if !addresses.is_empty() => {
                known.insert(key, addresses.clone());
                Ok(addresses)
            }
            outcome => match known.get(&key) {
                Some(remembered) => {
                    self.reuses.fetch_add(1, Ordering::Relaxed);
                    Ok(remembered.clone())
                }
                None => outcome,
            },
        }
    }

    /// Attempts that ran on remembered addresses because the lookup failed.
    #[cfg(test)]
    pub(crate) fn reuses(&self) -> u64 {
        self.reuses.load(Ordering::Relaxed)
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<(String, u16), Vec<SocketAddr>>> {
        self.known.lock().unwrap_or_else(|held| held.into_inner())
    }
}

#[cfg(test)]
#[path = "address_memory_spec.rs"]
mod spec;
