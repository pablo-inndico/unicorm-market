#!/usr/bin/env bash
set -euo pipefail
repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
guard="$repo_root/scripts/check-runtime-stabilization-slice.sh"
paths=(
  versions/v2/crates/market-observation/src/rpi_executed.rs
  versions/v2/crates/market-observation/src/rpi_executed/exact_sum.rs
  versions/v2/crates/market-observation/src/rpi_executed/exact_sum_spec.rs
  versions/v2/crates/market-observation/src/rpi_executed/arithmetic.rs
  versions/v2/crates/market-observation/src/rpi_executed/arithmetic_spec.rs
  versions/v2/crates/market-observation/src/rpi_executed/arithmetic_profile_spec.rs
  versions/v2/crates/market-observation/src/rpi_executed/snapshot.rs
  versions/v2/crates/market-observation/src/rpi_executed/continuation_exact_spec.rs
  versions/v2/crates/market-observation/src/rpi_executed/backing.rs
  versions/v2/crates/market-observation/src/rpi_executed/backing/slot.rs
  versions/v2/crates/market-observation/src/rpi_executed/backing/cursor.rs
  versions/v2/crates/market-observation/src/rpi_executed/continuation.rs
  versions/v2/crates/market-observation/src/rpi_executed/continuation/validation.rs
  versions/v2/crates/market-observation/src/rpi_executed/continuation/restore.rs
  versions/v2/crates/market-observation/src/rpi_executed/backing_spec.rs
  versions/v2/crates/market-observation/src/rpi_executed/backing_protocol_spec.rs
  versions/v2/crates/market-observation/src/rpi_executed/continuation_spec.rs
  versions/v2/crates/market-observation/src/rpi_executed/continuation_profile_spec.rs
  versions/v2/crates/market-observation/src/rpi_continuation_characterization_spec.rs
)
expect() {
  local wanted="$1" result
  shift
  if ! result="$("$guard" "$@" 2>&1)"; then
    echo "RPI classifier rejected approved paths: $result" >&2
    exit 1
  fi
  if [[ "$result" != "$wanted" ]]; then
    echo "Unexpected RPI classification: $result" >&2
    exit 1
  fi
}
reject() {
  if "$guard" "$@" >/dev/null 2>&1; then
    echo "RPI classifier accepted forbidden paths" >&2
    exit 1
  fi
}
expected="Slice stays within hotspot family: v2_rpi_continuation"
for path in "${paths[@]}"; do
  if [[ ! -f "$repo_root/$path" ]]; then echo "Missing approved RPI path: $path" >&2; exit 1; fi
  expect "$expected" "$path"
done
expect "$expected" "${paths[@]}"
shared=versions/v2/crates/market-observation/src/lib.rs
runtime=versions/v2/crates/runtime-service/src/continuation_model_allocation_spec.rs
expect "Slice stays within hotspot family: v2_oi_continuation" "$shared"
expect "Slice stays within hotspot family: v2_runtime_orchestration" "$runtime"
catalog=versions/v2/crates/market-observation/src/metric.rs
contract_tests=versions/v2/crates/market-observation/src/observation_spec.rs
expect "Slice stays within hotspot family: v2_shared_contracts" "$catalog" "$contract_tests"
reject "${paths[@]}" "$catalog"
reject "${paths[@]}" "$shared" "$runtime"
expect "Cross-family slice allowed: exact exports and historical model fixture" \
  --allow-cross-family "exact exports and historical model fixture" "${paths[@]}" "$shared" "$runtime"
for unknown in \
  versions/v2/crates/market-observation/src/rpi_executed/backing/codec.rs \
  versions/v2/crates/market-observation/src/rpi_depth.rs; do
  reject "$unknown"
  reject --allow-cross-family "unknown is still forbidden" "${paths[0]}" "$unknown"
done
echo "RPI continuation exact-family classifier regressions passed"
