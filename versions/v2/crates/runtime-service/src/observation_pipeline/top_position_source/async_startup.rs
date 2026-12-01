//! Test-only independent acknowledgement driver; production already loops maintenance.
use super::*;
impl Fixture {
    pub(super) fn activate(&mut self) {
        eprintln!("F3 async stage: apply and owner readiness");
        until(|| {
            self.coverage.begin();
            let applied = self.port().apply_settings(self.settings.clone());
            self.coverage
                .finish_attempt(self.pipeline.as_ref().unwrap());
            applied && self.port().ordinary_ready_for_test(&self.settings)
        });
        self.coverage.begin();
        self.port().observe_capture(true);
        eprintln!("F3 async stage: deterministic independent-mailbox probe");
        let shared = self.port().top_position_supervisor.shared.clone();
        let held = shared.mailbox.lock().unwrap();
        assert!(
            held.plan.is_none(),
            "probe requires no prior F3 publication"
        );
        until(|| self.port().maintain_positioning(self.settings.clone()));
        assert!(
            held.plan.is_none(),
            "F1 success fabricated an F3 acknowledgement"
        );
        assert_eq!(self.factory.counters().0, 0);
        drop(held);
        eprintln!("F3 async stage: maintain until actual source readiness");
        until(|| {
            let _ = self.port().maintain_positioning(self.settings.clone());
            self.factory.counters().0 == 1
        });
        self.coverage
            .finish_attempt(self.pipeline.as_ref().unwrap());
    }
}
