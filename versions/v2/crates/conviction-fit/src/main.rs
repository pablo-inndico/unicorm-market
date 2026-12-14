//! Fits the conviction's family weights walk-forward on the recorded run
//! folders and writes the result. RESEARCH ONLY, read-only on the runs.
//!
//! Usage: `v2-conviction-fit <flow-runs folder> <artifact.json>`.
use std::collections::BTreeMap;
use std::path::Path;

use rusqlite::{Connection, OpenFlags};
use v2_conviction_fit::{FAMILIES, HORIZON_US, ROW_US, rows::rows, walk::folds};
use v2_direction_host::LogRecord;

fn records(folder: &Path, into: &mut BTreeMap<u64, LogRecord>) -> Result<usize, String> {
    let path = folder.join("direction.sqlite");
    let db = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| e.to_string())?;
    let mut stmt = db
        .prepare("SELECT record FROM direction_measurement ORDER BY instant_us")
        .map_err(|e| e.to_string())?;
    let mut cursor = stmt.query([]).map_err(|e| e.to_string())?;
    let mut count = 0;
    while let Some(row) = cursor.next().map_err(|e| e.to_string())? {
        let text: String = row.get(0).map_err(|e| e.to_string())?;
        if let Ok(record) = v2_direction_store::decode_record(&text) {
            into.entry(record.instant_us).or_insert(record);
            count += 1;
        }
    }
    Ok(count)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (Some(runs), Some(out)) = (args.get(1), args.get(2)) else {
        eprintln!("usage: v2-conviction-fit <flow-runs folder> <artifact.json>");
        std::process::exit(2);
    };
    let mut all = BTreeMap::new();
    let mut folders: Vec<_> = std::fs::read_dir(runs)
        .expect("flow-runs folder")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.join("direction.sqlite").is_file())
        .collect();
    folders.sort();
    for folder in &folders {
        match records(folder, &mut all) {
            Ok(n) => eprintln!("{}: {n} records", folder.display()),
            Err(e) => eprintln!("{}: skipped, {e}", folder.display()),
        }
    }
    let ordered: Vec<LogRecord> = all.into_values().collect();
    let table = rows(&ordered);
    eprintln!("{} records, {} rows", ordered.len(), table.len());
    let result = folds(&table, 300);
    let mut lines = Vec::new();
    for fold in &result {
        println!(
            "day {} train {} test {} lambda {} | rank fitted {:+.3} equal {:+.3} | acted fitted {} {:+.2} bps, equal {} {:+.2} bps | {}",
            fold.day,
            fold.train_rows,
            fold.test_rows,
            fold.lambda,
            fold.fitted_rank,
            fold.equal_rank,
            fold.fitted_acted.0,
            fold.fitted_acted.1,
            fold.equal_acted.0,
            fold.equal_acted.1,
            if fold.passes() { "PASS" } else { "FAIL" }
        );
        let names: Vec<String> = FAMILIES
            .iter()
            .map(|f| (*f).to_owned())
            .chain(FAMILIES.iter().map(|f| format!("{f}*expansion")))
            .collect();
        let weights: serde_json::Map<String, serde_json::Value> = names
            .iter()
            .zip(&fold.model.beta)
            .map(|(n, b)| (n.clone(), serde_json::json!(b)))
            .collect();
        println!("  weights {}", serde_json::Value::Object(weights.clone()));
        lines.push(serde_json::json!({
            "test_day": fold.day, "train_rows": fold.train_rows, "test_rows": fold.test_rows,
            "lambda": fold.lambda, "fitted_rank": fold.fitted_rank, "equal_rank": fold.equal_rank,
            "fitted_acted": [fold.fitted_acted.0, fold.fitted_acted.1],
            "equal_acted": [fold.equal_acted.0, fold.equal_acted.1],
            "passes": fold.passes(), "weights": weights,
        }));
    }
    let all_pass = !result.is_empty() && result.iter().all(|f| f.passes());
    let artifact = serde_json::json!({
        "artifact": "conviction-family-weights", "version": 1, "research_only": true,
        "row_us": ROW_US, "horizon_us": HORIZON_US, "families": FAMILIES,
        "features": "family mean z, then family mean z x clamp(expansion - 1, -1, 1)",
        "gate": "fitted beats equal weights on Spearman and on the acted top 10% after a 10 bps round trip, every test day",
        "gate_passed": all_pass, "folds": lines,
        "limits": "records carry no level map, pulled depth, range or stretch; floor and ceiling are the zone map's",
    });
    std::fs::write(out, serde_json::to_string_pretty(&artifact).expect("json"))
        .expect("artifact written");
    println!("gate passed on every test day: {all_pass}");
    let models: std::collections::BTreeMap<i64, v2_conviction_fit::ridge::Model> =
        result.iter().map(|f| (f.day, f.model.clone())).collect();
    let outcome = v2_conviction_fit::replay::replay(&ordered, &models);
    let first_test = models.keys().next().copied().unwrap_or(i64::MAX);
    let equal_tested: Vec<_> = outcome
        .equal
        .closed
        .iter()
        .filter(|p| v2_conviction_fit::rows::day_of(p.opened_us) >= first_test)
        .cloned()
        .collect();
    let text = format!(
        "# Active replay of the conviction-managed position\n\nLive keys (cap 500, step 25, band 0.4, exit 1x median, 2 h day minimum, Risk role and room gate), taker 5 bps per change. Records lack the level map, range and stretch; spread and stale-book vetoes not replayed.\n\n{}\n{}\n{}",
        v2_conviction_fit::report::section(
            "Equal family weights (live), every day",
            &outcome.equal.closed
        ),
        v2_conviction_fit::report::section(
            "Equal family weights (live), test days only",
            &equal_tested
        ),
        v2_conviction_fit::report::section(
            "Fitted weights (trained on earlier days only), test days",
            &outcome.fitted.closed
        ),
    );
    let md = std::path::Path::new(out).with_extension("md");
    std::fs::write(&md, text).expect("report written");
    println!("replay report: {}", md.display());
}
