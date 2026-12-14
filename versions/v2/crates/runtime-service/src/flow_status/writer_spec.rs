//! The status file is replaced whole, and one that cannot be written
//! changes nothing else.
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;

use v2_market_data_binance::AdapterMonitor;

use super::*;
use crate::direction_owner::spec::{T0, operation};
use crate::flow_status::intake::IntakeRegistry;

fn fixed(value: u64) -> Read {
    Box::new(move || value)
}

fn publisher(published: u64) -> Publisher {
    Publisher {
        published: fixed(published),
        dropped: fixed(1),
        written: fixed(published - 1),
        failed: fixed(0),
        failures: fixed(0),
    }
}

fn sources(text: &str, tally: &Arc<StatusTally>) -> Sources {
    let intake: &'static IntakeRegistry = Box::leak(Box::default());
    intake.register("futures_depth", AdapterMonitor::idle());
    intake.register("spot", AdapterMonitor::idle());
    intake.register("futures_depth", AdapterMonitor::idle());
    Sources {
        process_started_us: 7,
        settings: operation(text),
        intake,
        tally: Arc::clone(tally),
        direction: publisher(40),
        rejected: Box::new(|| [0; 3]),
        flow: Some(publisher(12)),
        ledger: Some("restored".to_owned()),
    }
}

#[test]
fn the_status_is_gathered_from_the_counters_and_the_warm_up_follows_the_ladder() {
    let tally = Arc::new(StatusTally::default());
    let sources = sources("direction.mode = measure", &tally);
    let view = sources.view(99, 3);
    assert_eq!(
        (
            view.process_started_us,
            view.written_at_us,
            view.write_failures
        ),
        (7, 99, 3)
    );
    assert_eq!(view.settings_fingerprint, sources.settings.fingerprint());
    let routes: Vec<_> = view
        .routes
        .iter()
        .map(|route| (route.name, route.adapters))
        .collect();
    assert_eq!(routes, [("futures_depth", 2), ("spot", 1)]);
    assert_eq!((view.direction.published, view.direction.written), (40, 39));
    assert_eq!(view.flow.map(|flow| flow.published), Some(12));
    let ready = |seconds: u64| {
        let tally = Arc::new(StatusTally::default());
        (tally.event(T0), tally.event(T0 + seconds * 1_000_000));
        let warm = self::sources("direction.mode = measure", &tally)
            .view(0, 0)
            .warm_up;
        assert_eq!(warm.observed_us, seconds * 1_000_000);
        [warm.timing, warm.risk, warm.thesis, warm.context]
    };
    assert_eq!(ready(5), [false; 4]);
    assert_eq!(ready(6), [true, false, false, false]);
    assert_eq!(ready(61), [true, true, false, false]);
    assert_eq!(ready(601), [true, true, true, false]);
    // Two context rungs by default: the forty-minute one must be full.
    assert_eq!(ready(2_400), [true, true, true, false]);
    assert_eq!(ready(2_401), [true; 4]);
}

struct Scratch(PathBuf);
impl Scratch {
    fn new(name: &str) -> Self {
        let dir = format!("v2-flow-status-{}-{name}", std::process::id());
        let path = std::env::temp_dir().join(dir);
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

static CLOCK: AtomicU64 = AtomicU64::new(0);
fn clock() -> u64 {
    CLOCK.fetch_add(1, Ordering::Relaxed) + 1
}

fn wait_until(what: impl Fn() -> bool) {
    for _ in 0..400 {
        if what() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("never happened");
}

#[test]
fn the_file_is_replaced_whole_once_per_period() {
    let scratch = Scratch::new("replaced");
    let path = scratch.0.join("status.json");
    let tally = Arc::new(StatusTally::default());
    let sources = sources("direction.mode = measure", &tally);
    let writer = spawn(path.clone(), Duration::from_millis(10), sources, clock).unwrap();
    let written_at = |text: &str| {
        let (_, rest) = text.split_once("\"written_at_us\":")?;
        rest.split_once(',')?.0.parse::<u64>().ok()
    };
    let read = || std::fs::read_to_string(&path).ok();
    wait_until(|| read().as_deref().and_then(written_at).is_some());
    let first = read().and_then(|text| written_at(&text)).unwrap();
    wait_until(|| {
        read()
            .as_deref()
            .and_then(written_at)
            .is_some_and(|at| at > first + 1)
    });
    // Always one whole document, and nothing left beside it.
    let text = read().unwrap();
    assert!(
        text.starts_with("{\"format\":\"unicorm-flow-status/1\","),
        "{text}"
    );
    assert!(text.ends_with("\"status_write_failures\":0}"), "{text}");
    assert_eq!(text.matches("\"format\"").count(), 1);
    assert_eq!(writer.failures(), 0);
    drop(writer);
    let left: Vec<_> = std::fs::read_dir(&scratch.0).unwrap().flatten().collect();
    assert_eq!(left.len(), 1, "{left:?}");
}

#[test]
fn a_file_that_cannot_be_written_is_counted_and_the_writer_goes_on() {
    let scratch = Scratch::new("refused");
    let path = scratch.0.join("missing").join("status.json");
    let tally = Arc::new(StatusTally::default());
    let sources = sources("direction.mode = measure", &tally);
    let writer = spawn(path.clone(), Duration::from_millis(10), sources, clock).unwrap();
    wait_until(|| writer.failures() >= 2);
    // The decision path is untouched: the tally still takes its counts.
    tally.event(T0);
    assert_eq!(tally.read().last_event_us, Some(T0));
    // Once the folder exists the next document is written and tells of
    // the failures before it.
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    wait_until(|| path.exists());
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.ends_with("\"status_write_failures\":0}"), "{text}");
}

#[test]
fn runtime_budget_rejects_oversized_status_before_touching_the_temporary_file() {
    let scratch = Scratch::new("metadata-limit");
    let path = scratch.0.join("status.json");
    let temporary = scratch.0.join("status.json.tmp");
    std::fs::write(&path, b"previous status").unwrap();
    std::fs::write(&temporary, b"previous temporary").unwrap();
    let tally = Arc::new(StatusTally::default());
    let mut sources = sources(
        "direction.mode = measure\nretention.run_bytes = 2097152",
        &tally,
    );
    sources.ledger = Some("é".repeat(16_384));
    let writer = spawn(path.clone(), Duration::from_millis(10), sources, clock).unwrap();
    wait_until(|| writer.failures() > 0 || !temporary.exists());
    assert!(
        writer.failures() > 0,
        "oversized rendered bytes must count as a failed status write"
    );
    drop(writer);
    assert_eq!(std::fs::read(path).unwrap(), b"previous status");
    assert_eq!(std::fs::read(temporary).unwrap(), b"previous temporary");
}

#[test]
fn runtime_budget_accepts_exactly_the_status_byte_allowance() {
    let scratch = Scratch::new("metadata-boundary");
    let path = scratch.0.join("status.json");
    let limit = v2_direction_store::metadata_file_limit(2_097_152);
    let mut document = "é".repeat(limit as usize / 2);
    replace(&path, &document, limit).unwrap();
    document.push('!');
    assert_eq!(
        replace(&path, &document, limit).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    assert_eq!(std::fs::metadata(path).unwrap().len(), limit);
    assert!(!scratch.0.join("status.json.tmp").exists());
}
