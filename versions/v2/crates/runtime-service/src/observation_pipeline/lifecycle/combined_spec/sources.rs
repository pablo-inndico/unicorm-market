//! External-port doubles; production supervisors own every lifecycle operation.
use crate::observation_pipeline::{
    reference_source::{
        plan::{ReferenceFamily, ReferencePlan, ReferenceTransportKey},
        supervisor::{ReferenceSampler, ReferenceSamplerFactory},
    },
    rpi_depth_supervisor::{RpiDepthTransport, RpiDepthTransportFactory},
};
use std::sync::{Arc, Mutex};
use v2_market_data_binance::rpi_depth::{RpiDepthConfig, RpiDepthPayload};
use v2_market_observation::TypedObservation;

#[derive(Clone, Default)]
pub(super) struct Ports(pub Arc<Mutex<State>>);
#[derive(Default)]
pub(super) struct State {
    pub reference: [Lane; 2],
    pub rpi: Lane,
}
#[derive(Clone, Default)]
pub(super) struct Lane {
    pub starts: u64,
    pub stops: u64,
    pub identity: Option<(u64, u64)>,
    pub key: Option<ReferenceTransportKey>,
    pub pair: Option<String>,
}
fn index(f: ReferenceFamily) -> usize {
    match f {
        ReferenceFamily::FundingPolicy => 0,
        ReferenceFamily::ProviderBasis => 1,
    }
}
struct Reference {
    ports: Ports,
    family: ReferenceFamily,
    stopped: bool,
}
impl ReferenceSamplerFactory for Ports {
    fn start(
        &self,
        family: ReferenceFamily,
        plan: &ReferencePlan,
        _generation: u64,
    ) -> Result<Box<dyn ReferenceSampler>, String> {
        let mut s = self.0.lock().unwrap();
        let row = &mut s.reference[index(family)];
        row.starts += 1;
        row.identity = Some((plan.revision(), plan.fingerprint()));
        row.key = Some(plan.transport_key(family));
        Ok(Box::new(Reference {
            ports: self.clone(),
            family,
            stopped: false,
        }))
    }
}
impl ReferenceSampler for Reference {
    fn update_provenance(&mut self, revision: u64, fingerprint: u64) {
        self.ports.0.lock().unwrap().reference[index(self.family)].identity =
            Some((revision, fingerprint));
    }
    fn poll(&mut self) -> Result<Option<TypedObservation>, String> {
        Ok(None)
    }
    fn shutdown(&mut self) -> Result<(), String> {
        if !self.stopped {
            self.stopped = true;
            self.ports.0.lock().unwrap().reference[index(self.family)].stops += 1;
        }
        Ok(())
    }
}
impl Drop for Reference {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}
struct Rpi {
    ports: Ports,
    stopped: bool,
}
impl RpiDepthTransportFactory for Ports {
    fn start(&self, config: RpiDepthConfig) -> Result<Box<dyn RpiDepthTransport>, String> {
        let mut s = self.0.lock().unwrap();
        s.rpi.starts += 1;
        s.rpi.identity = Some((
            config.identity.source_revision,
            config.identity.source_fingerprint,
        ));
        s.rpi.pair = Some(config.identity.symbol);
        Ok(Box::new(Rpi {
            ports: self.clone(),
            stopped: false,
        }))
    }
}
impl RpiDepthTransport for Rpi {
    fn update_provenance(&mut self, revision: u64, fingerprint: u64) {
        self.ports.0.lock().unwrap().rpi.identity = Some((revision, fingerprint));
    }
    fn poll(&self) -> Option<RpiDepthPayload> {
        None
    }
    fn stop(&mut self) {
        if !self.stopped {
            self.stopped = true;
            self.ports.0.lock().unwrap().rpi.stops += 1;
        }
    }
}
impl Drop for Rpi {
    fn drop(&mut self) {
        self.stop();
    }
}
impl Ports {
    pub fn counts(&self) -> [(u64, u64); 3] {
        let s = self.0.lock().unwrap();
        [
            (s.reference[0].starts, s.reference[0].stops),
            (s.reference[1].starts, s.reference[1].stops),
            (s.rpi.starts, s.rpi.stops),
        ]
    }
    pub fn current(&self, revision: u64, fingerprint: u64) -> bool {
        let s = self.0.lock().unwrap();
        [&s.reference[0], &s.reference[1], &s.rpi]
            .into_iter()
            .all(|r| r.identity == Some((revision, fingerprint)))
    }
}
