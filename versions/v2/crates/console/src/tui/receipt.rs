//! Local receipt metadata; never a replacement for source/domain qualification.
use super::{offline_snapshot, App, Focus, OperatorSnapshot, UnixOperatorClient};

pub(super) struct ReadReceipt {
    received: bool,
    failure: Option<String>,
}
impl ReadReceipt {
    pub(super) fn received() -> Self {
        Self {
            received: true,
            failure: None,
        }
    }
    pub(super) fn missing() -> Self {
        Self {
            received: false,
            failure: Some("no snapshot received".into()),
        }
    }
    pub(super) fn failed(&mut self, error: &str) {
        self.failure = Some(
            error
                .chars()
                .take(256)
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect(),
        );
    }
    pub(super) fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }
    pub(super) fn banner(&self) -> Option<&'static str> {
        self.failure.as_ref().map(|_| {
            if self.received {
                "LAST SNAPSHOT"
            } else {
                "NO SNAPSHOT"
            }
        })
    }
}
impl App {
    pub(super) fn from_initial_reply(
        client: UnixOperatorClient,
        result: Result<OperatorSnapshot, String>,
    ) -> Self {
        let mut receipt = ReadReceipt::missing();
        let snapshot = match result {
            Ok(snapshot) => {
                receipt = ReadReceipt::received();
                snapshot
            }
            Err(error) => {
                receipt.failed(&error);
                offline_snapshot(format!("runtime unavailable: {error}"))
            }
        };
        let status = snapshot.status.clone();
        Self {
            client,
            #[cfg(feature = "roadmap-6-analysis")]
            book: super::book_controls::BookControls::default(),
            receipt,
            decision: super::decision_controls::DecisionControls::at(None),
            source_controls: super::source_controls::SourceControls::default(),
            snapshot,
            policy: Err("not queried".into()),
            top_account_policy: Err("not queried".into()),
            top_position_policy: Err("not queried".into()),
            focus: Focus::Main,
            selected_panel: 0,
            status,
            quit: false,
        }
    }
    pub(super) fn receive_snapshot(
        &mut self,
        result: Result<OperatorSnapshot, String>,
        command: bool,
    ) {
        match result {
            Ok(snapshot) => {
                let recovering = self.receipt.failure().is_some();
                self.snapshot = snapshot;
                self.receipt = ReadReceipt::received();
                if command || recovering {
                    self.status = self.snapshot.status.clone();
                }
            }
            Err(error) => {
                let message = if command {
                    format!(
                        "command response unavailable; outcome unconfirmed; refresh before retry: {error}"
                    )
                } else {
                    error
                };
                self.receipt.failed(&message);
                self.status = message;
            }
        }
    }
}
#[cfg(test)]
#[path = "receipt_spec.rs"]
mod spec;
