#!/usr/bin/env bash
# V2-7 Risk boundary: pure crates, one-way dependencies, bounded production files.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
crates="$root/crates"
fail() { echo "Risk boundary violation: $1" >&2; exit 1; }
# 1. Base crates never depend on the risk layer.
for base in runtime-core analysis-contracts; do
  if grep -nE 'risk-contracts|risk-engine|execution-economics' "$crates/$base/Cargo.toml"; then
    fail "$base depends on the risk layer"
  fi
done
# 2. risk-contracts sits below both; risk-engine never imports concrete economics or analysis.
if grep -nE 'risk-engine|execution-economics|market-analysis' "$crates/risk-contracts/Cargo.toml"; then
  fail "risk-contracts depends upward"
fi
if grep -nE 'execution-economics|market-analysis' "$crates/risk-engine/Cargo.toml"; then
  fail "risk-engine depends on a concrete economics or analysis implementation"
fi
if grep -nE 'risk-engine|market-analysis' "$crates/execution-economics/Cargo.toml"; then
  fail "execution-economics depends on risk-engine or concrete analysis"
fi
# 3. No venue, dataset, console, I/O, clock, thread or lock in any risk crate.
for crate in risk-contracts execution-economics risk-engine; do
  if grep -nE 'market-data-binance|market-dataset|v2-console|runtime-service' "$crates/$crate/Cargo.toml"; then
    fail "$crate depends on an adapter, storage or composition crate"
  fi
  if grep -rnE 'std::fs|std::net|std::thread|std::time|SystemTime|Instant::now|Mutex|RwLock|UnixStream|TcpStream|rusqlite|parquet|ratatui|format!\(' \
      --include='*.rs' --exclude='*_spec.rs' --exclude='test_support.rs' "$crates/$crate/src"; then
    fail "$crate production code performs I/O, reads a clock, locks or formats text"
  fi
  # 4. Production files stay below 300 lines.
  while IFS= read -r file; do
    lines=$(wc -l < "$file")
    if [ "$lines" -ge 300 ]; then fail "$file has $lines lines"; fi
  done < <(find "$crates/$crate/src" -name '*.rs' ! -name '*_spec.rs' ! -name 'test_support.rs')
done
# 5. The simulation composes the risk crates only: no venue, storage, runtime or network.
if grep -nE 'market-data-binance|market-dataset|v2-console|runtime-service|market-analysis' "$crates/risk-simulation/Cargo.toml"; then
  fail "risk-simulation depends on an adapter, storage, analysis or the runtime service"
fi
if grep -rnE 'std::fs|std::net|std::thread|SystemTime|Instant::now|UnixStream|TcpStream|std::env' --include='*.rs' "$crates/risk-simulation/src"; then
  fail "risk-simulation performs I/O, reads a clock or reads the environment"
fi
for crate in risk-contracts execution-economics risk-engine; do
  if grep -n 'risk-simulation' "$crates/$crate/Cargo.toml"; then fail "$crate depends on the simulation"; fi
done
# 6. The live shadow reads public data only: it must never link an order or account path.
if grep -rnE 'api[_-]?key|secret|signature|/fapi/v1/order|listenKey|X-MBX-APIKEY' --include='*.rs' -i "$crates/risk-shadow/src"; then
  fail "risk-shadow references credentials or an order endpoint"
fi
for crate in risk-contracts execution-economics risk-engine risk-simulation; do
  if grep -nE 'risk-shadow|rusqlite|market-data-binance' "$crates/$crate/Cargo.toml"; then
    fail "$crate depends on the live shadow, SQLite or the venue adapter"
  fi
done
# 7. Entry signals are pure and standalone; the signal shadow reads public data only.
if grep -nE '^v2-|rusqlite' "$crates/entry-signals/Cargo.toml" | grep -v '^[0-9]*:name' | grep -v 'v2-operation-settings'; then
  fail "entry-signals depends on a crate other than the operation settings contract"
fi
# Operation settings are a pure contract: no dependency, no I/O, no clock.
if sed -n '/^\[dependencies\]/,$p' "$crates/operation-settings/Cargo.toml" | grep -nE '^[a-z]'; then
  fail "operation-settings has a dependency"
fi
if grep -rnE 'std::fs|std::net|std::thread|std::time|SystemTime|Instant::now|Mutex|RwLock' \
    --include='*.rs' "$crates/operation-settings/src"; then
  fail "operation-settings performs I/O, reads a clock or locks"
fi
# Operating parameters live in the operation settings, not in the signal code.
if grep -rnE '^(pub )?const [A-Z_]+: (f64|usize) =' --include='*.rs' --exclude='*_spec.rs' \
    "$crates/entry-signals/src" "$crates/signal-shadow/src" | grep -vE 'CAPACITY|MAX_EVENTS_PER_TURN'; then
  fail "a numeric operating parameter is hard-coded in the signal layer"
fi
if grep -rnE 'std::fs|std::net|std::thread|std::time|SystemTime|Instant::now|Mutex|RwLock|rusqlite|format!\(' \
    --include='*.rs' --exclude='*_spec.rs' "$crates/entry-signals/src"; then
  fail "entry-signals production code performs I/O, reads a clock, locks or formats text"
fi
if grep -rnE 'api[_-]?key|secret|signature|/fapi/v1/order|listenKey|X-MBX-APIKEY' --include='*.rs' -i "$crates/signal-shadow/src"; then
  fail "signal-shadow references credentials or an order endpoint"
fi
for crate in risk-contracts execution-economics risk-engine risk-simulation risk-shadow; do
  if grep -nE 'signal-shadow|entry-signals' "$crates/$crate/Cargo.toml"; then
    fail "$crate depends on the signal layer"
  fi
done
while IFS= read -r file; do
  lines=$(wc -l < "$file")
  if [ "$lines" -ge 300 ]; then fail "$file has $lines lines"; fi
done < <(find "$crates/operation-settings/src" "$crates/entry-signals/src" "$crates/signal-shadow/src" "$crates/risk-simulation/src" -name '*.rs' ! -name '*_spec.rs')
echo "Risk engine dependency, purity and size boundaries passed"
