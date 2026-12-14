//! Ordinary operator transport; domain decoder and typed command semantics stay unchanged.
use super::{decode_runtime_response, positioning_policy, top_account_policy, top_position_policy};
use crate::operator_control::wire_command;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use v2_runtime_core::{OperatorCommand, OperatorPort, OperatorSnapshot};

pub(super) struct UnixOperatorClient {
    pub(super) socket: PathBuf,
}
impl UnixOperatorClient {
    pub(super) fn new() -> Self {
        Self {
            socket: std::env::var("V2_RUNTIME_SOCKET")
                .map(PathBuf::from)
                .unwrap_or_else(|_| PathBuf::from("versions/v2/.runtime/runtime.sock")),
        }
    }
    fn request(&self, command: &str) -> Result<OperatorSnapshot, String> {
        self.request_at(command, Instant::now() + super::exchange::QUERY_BUDGET)
    }
}

impl UnixOperatorClient {
    pub(super) fn request_at(
        &self,
        command: &str,
        deadline: Instant,
    ) -> Result<OperatorSnapshot, String> {
        let frame = super::exchange::request(&self.socket, command, deadline)?;
        decode_at(&frame, deadline, Instant::now)
    }
}

fn decode_at(
    frame: &str,
    deadline: Instant,
    mut now: impl FnMut() -> Instant,
) -> Result<OperatorSnapshot, String> {
    super::exchange::remaining(deadline, now())?;
    let result = decode_runtime_response(frame.trim());
    super::exchange::remaining(deadline, now())?;
    result
}

impl OperatorPort for UnixOperatorClient {
    fn observation_controls(&mut self) -> Result<v2_runtime_core::ObservationControlsView, String> {
        super::source_controls::request(self)
    }
    fn global_account_policy(
        &mut self,
    ) -> Result<v2_runtime_core::GlobalAccountPolicyView, String> {
        positioning_policy::request(self)
    }
    fn top_account_policy(&mut self) -> Result<v2_runtime_core::TopAccountPolicyView, String> {
        top_account_policy::request(self, std::time::Instant::now() + Duration::from_millis(100))
    }
    fn top_position_policy(&mut self) -> Result<v2_runtime_core::TopPositionPolicyView, String> {
        top_position_policy::request(self, std::time::Instant::now() + Duration::from_millis(100))
    }
    fn snapshot(&mut self) -> Result<OperatorSnapshot, String> {
        self.request("SNAPSHOT")
    }

    fn execute(&mut self, command: OperatorCommand) -> Result<OperatorSnapshot, String> {
        self.request(&wire_command(command))
    }
}

#[cfg(test)]
#[path = "client_spec.rs"]
mod spec;
