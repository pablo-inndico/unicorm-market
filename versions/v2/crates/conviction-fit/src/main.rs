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

/// Days up to this one (2026-12-12, Madrid) choose the rule; later days judge it.
const CHOICE_LAST_DAY: i64 = 20_799;

/// One-minute candles from a CSV of `open_ms,open,high,low,close,
/// base_volume,quote_volume,taker_buy_base`.
fn read_candles(path: &str) -> Vec<v2_conviction_fit::zones::Candle> {
    let text = std::fs::read_to_string(path).expect("candles file");
    text.lines()
        .filter_map(|line| {
            let f: Vec<f64> = line.split(',').filter_map(|x| x.parse().ok()).collect();
            (f.len() == 8 && f[5] > 0.0).then(|| v2_conviction_fit::zones::Candle {
                open_us: f[0] as u64 * 1_000,
                close: f[4],
                low: f[3],
                high: f[2],
                quote: f[6],
                buy_share: f[7] / f[5],
            })
        })
        .collect()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (Some(runs), Some(out)) = (args.get(1), args.get(2)) else {
        eprintln!(
            "usage: v2-conviction-fit <flow-runs folder> <artifact.json> [candles.csv] [zones]"
        );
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
    let candles = args.get(3).map(|path| read_candles(path));
    // The candles feed the trend; `zones` as fourth argument adds the zones.
    let for_zones = candles
        .clone()
        .filter(|_| args.get(4).is_some_and(|a| a == "zones"));
    let mut zones = for_zones.clone().map(v2_conviction_fit::zones::Zones::new);
    let table = rows(&ordered, zones.as_mut());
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
    let mut lanes = if std::env::var("V2_LANES").is_ok_and(|v| v == "timed") {
        v2_conviction_fit::lanes::timed()
    } else {
        v2_conviction_fit::lanes::all()
    };
    let evidence: Vec<v2_conviction_fit::step::Step> = std::env::var("EVIDENCE_LOG")
        .ok()
        .map(|path| {
            std::fs::read_to_string(path)
                .expect("evidence log")
                .lines()
                .filter_map(v2_conviction_fit::step::Step::of_line)
                .collect()
        })
        .unwrap_or_default();
    let switch_us = evidence.first().map_or(u64::MAX, |s| s.at_us);
    eprintln!("evidence log: {} steps", evidence.len());
    // After the switch the records still give the mid every second (the
    // volatility windows need it); the readings come from the log alone.
    let mut late: Vec<v2_conviction_fit::step::Step> = ordered
        .iter()
        .filter(|r| r.instant_us >= switch_us)
        .filter_map(v2_conviction_fit::step::Step::of_record)
        .map(|step| v2_conviction_fit::step::Step {
            readings: Vec::new(),
            risk: None,
            ..step
        })
        .chain(evidence)
        .collect();
    late.sort_by_key(|step| step.at_us);
    let steps = ordered
        .iter()
        .filter(|r| r.instant_us < switch_us)
        .filter_map(v2_conviction_fit::step::Step::of_record)
        .chain(late);
    v2_conviction_fit::replay::replay(
        steps,
        &models,
        &mut lanes,
        for_zones.map(v2_conviction_fit::zones::Zones::new),
        candles.map(v2_conviction_fit::trend::Trend::new),
    );
    let text = v2_conviction_fit::lanes::report(&lanes, CHOICE_LAST_DAY);
    let md = std::path::Path::new(out).with_extension("md");
    std::fs::write(&md, text).expect("report written");
    println!("replay report: {}", md.display());
}
