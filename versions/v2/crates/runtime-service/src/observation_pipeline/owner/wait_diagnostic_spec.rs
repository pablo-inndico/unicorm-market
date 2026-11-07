//! TEST-only original wait evidence; never a completion or recovery authority.
use std::cell::Cell;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::observation_pipeline::owner) enum Phase {
    Startup,
    Shutdown,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub(in crate::observation_pipeline::owner) enum Gate {
    Disposable,
    OrdinaryWork,
    ChildResult,
    RecoveryComplete,
    Quiescent,
    Publishers,
    OrdinaryEmpty,
    Losses,
    AuditEmpty,
    CurrentAuditEmpty,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::observation_pipeline::owner) struct Trace {
    pub phase: Phase,
    pub iterations: u64,
    pub refreshed: u64,
    pub refresh_refused: u64,
    pub ever_ready: bool,
    pub evaluated: u16,
    pub first_false: Option<Gate>,
    pub false_counts: [u64; 10],
    pub saturated: bool,
}
impl Trace {
    fn new(phase: Phase) -> Self {
        Self {
            phase,
            iterations: 0,
            refreshed: 0,
            refresh_refused: 0,
            ever_ready: false,
            evaluated: 0,
            first_false: None,
            false_counts: [0; 10],
            saturated: false,
        }
    }
}
#[derive(Clone, Copy)]
struct Record {
    id: u64,
    trace: Trace,
}
thread_local! {
    static CURRENT: Cell<Option<Record>> = const { Cell::new(None) };
    static NEXT: Cell<u64> = const { Cell::new(0) };
    static FAULT: Cell<bool> = const { Cell::new(false) };
}
pub(in crate::observation_pipeline::owner) struct Scope {
    id: u64,
    previous: Option<Record>,
    thread_bound: std::marker::PhantomData<std::rc::Rc<()>>,
}
impl Scope {
    pub fn begin(phase: Phase) -> Self {
        let id = NEXT.with(|slot| {
            let Some(id) = slot.get().checked_add(1) else {
                FAULT.with(|fault| fault.set(true));
                return u64::MAX;
            };
            slot.set(id);
            id
        });
        let mut trace = Trace::new(phase);
        trace.saturated = id == u64::MAX;
        let previous = CURRENT.with(|slot| slot.replace(Some(Record { id, trace })));
        Self {
            id,
            previous,
            thread_bound: std::marker::PhantomData,
        }
    }
    pub fn snapshot(&self) -> Result<Trace, &'static str> {
        if FAULT.with(Cell::get) {
            return Err("wait trace protocol fault");
        }
        CURRENT.with(|slot| {
            slot.get()
                .filter(|record| record.id == self.id)
                .map(|record| record.trace)
                .ok_or("wait trace suspended or absent")
        })
    }
}
impl Drop for Scope {
    fn drop(&mut self) {
        CURRENT.with(|slot| {
            if FAULT.with(Cell::get) || slot.get().is_none_or(|r| r.id != self.id) {
                FAULT.with(|fault| fault.set(true));
                slot.set(None);
            } else {
                slot.set(self.previous);
            }
        });
    }
}

fn increment(value: &mut u64, saturated: &mut bool) {
    if let Some(next) = value.checked_add(1) {
        *value = next;
    } else {
        *saturated = true;
    }
}
fn update(phase: Phase, apply: impl FnOnce(&mut Trace)) {
    CURRENT.with(|slot| {
        if let Some(mut record) = slot.get() {
            if record.trace.phase != phase {
                FAULT.with(|fault| fault.set(true));
                return;
            }
            apply(&mut record.trace);
            slot.set(Some(record));
        }
    });
}
pub(in crate::observation_pipeline::owner) fn begin_step() {
    update(Phase::Shutdown, |trace| {
        increment(&mut trace.iterations, &mut trace.saturated);
        trace.evaluated = 0;
        trace.first_false = None;
    });
}
pub(in crate::observation_pipeline::owner) fn note_gate(gate: Gate, passed: bool) -> bool {
    update(Phase::Shutdown, |trace| {
        trace.evaluated |= 1 << gate as u8;
        if !passed {
            trace.first_false.get_or_insert(gate);
            increment(&mut trace.false_counts[gate as usize], &mut trace.saturated);
        }
    });
    passed
}
pub(in crate::observation_pipeline::owner) fn startup(refreshed: bool, ready: bool) {
    update(Phase::Startup, |trace| {
        increment(&mut trace.iterations, &mut trace.saturated);
        let count = if refreshed {
            &mut trace.refreshed
        } else {
            &mut trace.refresh_refused
        };
        increment(count, &mut trace.saturated);
        trace.ever_ready |= ready;
    });
}

#[test]
fn wait_notes_are_disabled_without_a_scoped_probe() {
    begin_step();
    assert!(!note_gate(Gate::ChildResult, false));
    startup(false, false);
    assert!(CURRENT.with(Cell::get).is_none());
}

#[test]
fn nested_wait_scope_restores_outer_state_after_unwind() {
    let outer = Scope::begin(Phase::Startup);
    startup(true, false);
    let before = outer.snapshot().unwrap();
    let interrupted = std::panic::catch_unwind(|| {
        let inner = Scope::begin(Phase::Shutdown);
        assert!(outer.snapshot().is_err());
        assert_eq!(inner.snapshot().unwrap().phase, Phase::Shutdown);
        panic!("controlled nested trace unwind");
    });
    assert!(interrupted.is_err());
    assert_eq!(outer.snapshot(), Ok(before));
    drop(outer);
    assert!(CURRENT.with(Cell::get).is_none());
}

#[test]
fn original_false_gate_keeps_later_predicates_unsampled() {
    let scope = Scope::begin(Phase::Shutdown);
    begin_step();
    let later = Cell::new(false);
    let result = note_gate(Gate::ChildResult, false)
        && note_gate(Gate::RecoveryComplete, {
            later.set(true);
            true
        });
    assert!(!result && !later.get());
    let trace = scope.snapshot().unwrap();
    assert_eq!(trace.iterations, 1);
    assert_eq!(trace.evaluated, 1 << Gate::ChildResult as u8);
    assert_eq!(trace.first_false, Some(Gate::ChildResult));
    assert_eq!(trace.false_counts[Gate::ChildResult as usize], 1);
    assert_eq!(trace.false_counts[Gate::RecoveryComplete as usize], 0);
}

#[test]
fn startup_refresh_refusal_and_readiness_remain_distinct() {
    let scope = Scope::begin(Phase::Startup);
    startup(false, false);
    startup(true, true);
    let trace = scope.snapshot().unwrap();
    assert_eq!(trace.iterations, 2);
    assert_eq!((trace.refreshed, trace.refresh_refused), (1, 1));
    assert!(trace.ever_ready);
}

#[test]
fn wait_counter_saturation_is_visible_and_never_wraps() {
    let scope = Scope::begin(Phase::Shutdown);
    CURRENT.with(|slot| {
        let mut record = slot.get().unwrap();
        record.trace.iterations = u64::MAX;
        slot.set(Some(record));
    });
    begin_step();
    let trace = scope.snapshot().unwrap();
    assert_eq!(trace.iterations, u64::MAX);
    assert!(trace.saturated);
}

#[path = "wait_diagnostic_binding_spec.rs"]
mod binding;

#[test]
fn exhausted_scope_identity_cannot_alias_another_probe() {
    let previous = NEXT.with(|slot| slot.replace(u64::MAX));
    let scope = Scope::begin(Phase::Startup);
    let result = scope.snapshot();
    drop(scope);
    // Restore this known scalar TEST fixture before assertions.
    NEXT.with(|slot| slot.set(previous));
    FAULT.with(|slot| slot.set(false));
    assert!(
        result.is_err(),
        "exhausted scope identity was reported as valid"
    );
}
