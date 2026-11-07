use super::{Gate, Phase, Scope};

#[test]
fn held_binding_reports_original_child_gate_without_sampling_later_authority() {
    use super::super::{fixture, shutdown};
    let (mut owner, _audit, root) = fixture("original-wait-bound", false);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    let mut reads = 0;
    let before = loop {
        let mut sample = owner.supervisor.fixture_diagnostic();
        reads += 1;
        if reads == 1 {
            sample.publication = None; // Controlled first unreadable sample.
        }
        if sample.publication.is_some()
            || sample.publication_poisoned
            || sample.faulted
            || !sample.running
            || sample.joined.is_some()
            || std::time::Instant::now() >= deadline
        {
            break sample;
        }
        std::thread::sleep(std::time::Duration::from_micros(1_000));
    };
    let binding = owner.authority.bind_exact("original-wait-bound");
    let scope = Scope::begin(Phase::Shutdown);
    let complete = owner.shutdown_step(&mut |_| {});
    let trace = scope.snapshot();
    let pending = owner.supervisor.fixture_diagnostic();
    let timed_out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        shutdown(&mut owner);
    }));
    let restored = scope.snapshot();
    drop(scope);
    drop(binding);
    // Both diagnostic values remain retained through actual native cleanup;
    // neither may own a recorder/binding alias that delays it.
    shutdown(&mut owner);
    let joined = owner.supervisor.is_finished();
    assert!(reads >= 2, "controlled unreadable sample was not retried");
    assert!(!complete && joined);
    let trace = trace.unwrap();
    assert_eq!(
        restored,
        Ok(trace),
        "timeout erased the outer original trace"
    );
    assert_eq!(trace.first_false, Some(Gate::ChildResult));
    assert_eq!(trace.evaluated & (1 << Gate::RecoveryComplete as u8), 0);
    assert_eq!(trace.evaluated & (1 << Gate::Quiescent as u8), 0);
    assert!(before.running && !before.faulted && before.joined.is_none());
    assert!(
        before
            .publication
            .is_some_and(|(_, aliases)| aliases.is_some())
    );
    assert!(
        pending.joined.is_none(),
        "retained binding cannot certify actual join"
    );
    assert!(!before.publication_poisoned);
    let failure = timed_out.expect_err("held original binding unexpectedly allowed shutdown");
    let text = failure
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| failure.downcast_ref::<&str>().copied())
        .expect("original timeout assertion must retain its formatted message");
    assert!(text.contains("retained owner cleanup did not complete"));
    assert!(text.contains("first_false: Some(ChildResult)"));
    assert!(text.contains("joined: None"));
    assert!(text.contains("root=UNAVAILABLE_ON_OWNER_STATE"));
    let inner_polls: u64 = text
        .split_once("iterations: ")
        .unwrap()
        .1
        .split(',')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        inner_polls <= 2_500,
        "cold controller busy-polled {inner_polls} times in its original two-second wait"
    );
    std::fs::remove_dir_all(root).unwrap();
}
