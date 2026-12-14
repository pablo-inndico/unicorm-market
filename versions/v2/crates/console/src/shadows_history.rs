//! The shadow positions of the earlier runs beside the live one: each
//! sibling run folder's chain log, read-only, its `kind=position` rows
//! only. A finished run does not change, so each log is read again only
//! when its file changed.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use v2_execution_store::{FlowRow, SqliteFlowLog};

type Cache = HashMap<PathBuf, (SystemTime, Vec<FlowRow>)>;

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

fn positions(log: &Path) -> Vec<FlowRow> {
    let Ok(changed) = std::fs::metadata(log).and_then(|meta| meta.modified()) else {
        return Vec::new();
    };
    let mut guard = CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let cache = guard.get_or_insert_with(HashMap::new);
    if let Some((seen, rows)) = cache.get(log) {
        if *seen == changed {
            return rows.clone();
        }
    }
    let rows = SqliteFlowLog::read_positions(log).unwrap_or_default();
    cache.insert(log.to_path_buf(), (changed, rows.clone()));
    rows
}

/// The position rows of every `run-*` folder beside `current`, with the
/// folder's name, oldest folder first.
#[must_use]
pub fn earlier(current: &Path) -> Vec<(String, Vec<FlowRow>)> {
    let Some(parent) = current.parent() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut folders: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("run-"))
                && path.as_path() != current
        })
        .collect();
    folders.sort();
    folders
        .into_iter()
        .filter_map(|folder| {
            let rows = positions(&folder.join("entry-flow.sqlite"));
            let name = folder.file_name()?.to_str()?.to_owned();
            (!rows.is_empty()).then_some((name, rows))
        })
        .collect()
}

/// `run-20261214T201750Z-t5b` as `20:17 t5b`.
pub fn run_label(run: &str) -> String {
    let Some((_, rest)) = run.split_once('T') else {
        return run.to_owned();
    };
    let suffix = rest.split_once('-').map_or("", |(_, tail)| tail);
    let hhmm = rest.get(..4).unwrap_or(rest);
    format!(
        "{}:{} {suffix}",
        &hhmm[..2.min(hhmm.len())],
        hhmm.get(2..).unwrap_or("")
    )
}

/// The only position source the journal shows: the conviction-managed
/// position. The supervisor's rows stay in their logs, unshown.
pub const SHOWN_SOURCE: &str = "exposure";

fn shown(rows: &[FlowRow]) -> Vec<FlowRow> {
    rows.iter()
        .filter(|row| row.source == SHOWN_SOURCE)
        .cloned()
        .collect()
}

/// The positions of the earlier runs and of `current`'s `rows`, oldest
/// first, each with the run it was recorded in; only `SHOWN_SOURCE`.
#[must_use]
pub fn journal(current: &std::path::Path, rows: &[FlowRow]) -> Vec<crate::shadows_view::ShadowRow> {
    let name = |folder: &std::path::Path| {
        folder
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("")
            .to_owned()
    };
    let mut all: Vec<crate::shadows_view::ShadowRow> = crate::shadows_history::earlier(current)
        .into_iter()
        .flat_map(|(run, rows): (String, Vec<FlowRow>)| {
            crate::shadows_view::shadows(&shown(&rows))
                .into_iter()
                .map(move |mut shadow| {
                    shadow.run.clone_from(&run);
                    if shadow.closed_at_us.is_none() {
                        // An earlier run stopped with it open: it never closed.
                        "stopped".clone_into(&mut shadow.reason);
                        "the run was stopped while it was open".clone_into(&mut shadow.why_closed);
                    }
                    shadow
                })
        })
        .collect();
    let live = name(current);
    all.extend(
        crate::shadows_view::shadows(&shown(rows))
            .into_iter()
            .map(|mut shadow| {
                shadow.run.clone_from(&live);
                shadow
            }),
    );
    all.sort_by_key(|shadow| shadow.opened_at_us);
    all
}

#[cfg(test)]
mod spec {
    use v2_execution_store::FlowRow;

    fn row(source: &str, verdict: &str) -> FlowRow {
        FlowRow {
            at_us: 60_000_000,
            kind: "position".into(),
            source: source.into(),
            side: "long".into(),
            verdict: verdict.into(),
            rules: String::new(),
            settings_fingerprint: 7,
            detail: "mid=100;after_quote=25".into(),
        }
    }

    #[test]
    fn the_journal_shows_only_the_conviction_managed_position() {
        let folder = std::env::temp_dir()
            .join("unicorm-journal-spec-none")
            .join("run-x");
        let rows = [row("supervisor", "Opened"), row("exposure", "Opened")];
        let journal = super::journal(&folder, &rows);
        assert_eq!(journal.len(), 1);
        assert_eq!(super::journal(&folder, &rows[..1]).len(), 0);
    }
}
