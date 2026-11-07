#!/usr/bin/env bash

set -euo pipefail

v2_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
adapter="$v2_root/crates/market-data-binance/src/adapter_contract.rs"

require_text() {
  local pattern="$1"
  local reason="$2"
  if ! rg -q --fixed-strings "$pattern" "$adapter"; then
    echo "Market-route guard failed: $reason" >&2
    exit 1
  fi
}

require_text 'wss://fstream.binance.com/public/stream' \
  'the Futures depth route must use Binance /public/stream'
require_text 'wss://fstream.binance.com/market/stream' \
  'regular Futures evidence must use Binance /market/stream'

if rg -n 'wss://fstream\.binance\.com/(stream|ws)(["?]|$)' \
  "$v2_root/crates/market-data-binance/src" \
  "$v2_root/crates/runtime-service/src"; then
  echo 'Market-route guard failed: a decommissioned legacy Futures route remains' >&2
  exit 1
fi

rpi_source="$v2_root/crates/runtime-service/src/observation_pipeline/rpi_depth_source.rs"
if ! rg -q --fixed-strings \
  'const USD_M_WEBSOCKET_ENDPOINT: &str = "wss://fstream.binance.com/public/ws";' \
  "$rpi_source"; then
  echo 'Market-route guard failed: the dedicated RPI route is absent or ambiguous' >&2
  exit 1
fi

rpi_live="$v2_root/crates/market-data-binance/src/rpi_depth_spec/live.rs"
if ! rg -q --fixed-strings \
  'websocket_endpoint: "wss://fstream.binance.com/public/ws".to_owned(),' \
  "$rpi_live"; then
  echo 'Market-route guard failed: the RPI live proof does not exercise /public/ws' >&2
  exit 1
fi

for relative in \
  crates/market-data-binance/src/lib.rs \
  crates/market-data-binance/src/adapter_contract.rs \
  crates/market-data-binance/src/adapter_telemetry.rs \
  crates/market-data-binance/src/clock.rs \
  crates/market-data-binance/src/futures_worker.rs \
  crates/market-data-binance/src/open_interest.rs \
  crates/market-data-binance/src/spot_adapter.rs \
  crates/market-dataset/src/recorder.rs \
  crates/runtime-core/src/coordinator.rs \
  crates/runtime-core/src/operator_wire.rs \
  crates/runtime-core/src/operator_wire_values.rs \
  crates/runtime-core/src/session_runtime.rs \
  crates/runtime-core/src/telemetry.rs \
  crates/runtime-service/src/adapter_authority.rs \
  crates/runtime-service/src/evidence_pipeline.rs \
  crates/runtime-service/src/workers.rs \
  crates/runtime-service/src/operator_snapshot.rs \
  crates/console/src/evidence_view.rs \
  crates/console/src/runtime_health_latency.rs \
  crates/console/src/runtime_health_view.rs
do
  lines="$(wc -l < "$v2_root/$relative" | tr -d ' ')"
  if (( lines > 300 )); then
    echo "Market-route guard failed: $relative has $lines lines (limit 300)" >&2
    exit 1
  fi
done

echo 'V2 Futures route and bounded-slice guard passed'
