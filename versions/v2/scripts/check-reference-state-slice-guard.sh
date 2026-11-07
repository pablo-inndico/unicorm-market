#!/usr/bin/env bash
set -euo pipefail
repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
guard="$repo_root/scripts/check-runtime-stabilization-slice.sh"
expected="Slice stays within hotspot family: v2_reference_continuation"
paths=(
  versions/v2/crates/market-observation/src/reference.rs
  versions/v2/crates/market-observation/src/reference/state.rs
  versions/v2/crates/market-observation/src/reference/period.rs
  versions/v2/crates/market-observation/src/reference/period/checkpoint.rs
  versions/v2/crates/market-observation/src/reference/state/continuation.rs
  versions/v2/crates/market-observation/src/reference/state/continuation/validation.rs
  versions/v2/crates/market-observation/src/reference/state/continuation/facts.rs
  versions/v2/crates/market-observation/src/reference/period/continuation.rs
  versions/v2/crates/market-observation/src/reference/period/continuation/validation.rs
  versions/v2/crates/market-observation/src/reference/period/checkpoint/continuation.rs
  versions/v2/crates/market-observation/src/reference/period/checkpoint/continuation/validation.rs
  versions/v2/crates/market-observation/src/reference/state/continuation_spec.rs
  versions/v2/crates/market-observation/src/reference/state/continuation_validation_spec.rs
  versions/v2/crates/market-observation/src/reference/state/continuation_fixture_spec.rs
)
expect_output() {
  local wanted="$1"
  shift
  local result
  if ! result="$("$guard" "$@" 2>&1)"; then
    echo "Reference state classifier rejected approved path(s): $result" >&2
    exit 1
  fi
  if [[ "$result" != "$wanted" ]]; then
    echo "Reference classifier output changed: $result" >&2
    exit 1
  fi
}
reject() {
  local result
  if result="$("$guard" "$@" 2>&1)"; then
    echo "Reference classifier accepted unapproved family combination: $result" >&2
    exit 1
  fi
}
for path in "${paths[@]}"; do
  if [[ ! -f "$repo_root/$path" ]]; then
    echo "Missing Reference state source: $path" >&2
    exit 1
  fi
  expect_output "$expected" "$path"
done
expect_output "$expected" "${paths[@]}"
shared=versions/v2/crates/market-observation/src/lib.rs
expect_output "Slice stays within hotspot family: v2_oi_continuation" "$shared"
reject "${paths[@]}" "$shared"
expect_output "Cross-family slice allowed: shared crate-root exports only" \
  --allow-cross-family "shared crate-root exports only" "${paths[@]}" "$shared"
for path in \
  versions/v2/crates/market-observation/src/reference/state/continuation/codec.rs \
  versions/v2/crates/market-observation/src/reference/divergence.rs; do
  reject "$path"
  reject --allow-cross-family "unknown paths remain forbidden" "${paths[0]}" "$path"
done
runtime=versions/v2/crates/runtime-service/src/observation_pipeline/reference_owner.rs
reject "${paths[0]}" "$runtime"
expect_output "Cross-family slice allowed: fixture known contract" \
  --allow-cross-family "fixture known contract" "${paths[0]}" "$runtime"
echo "Reference continuation exact-family classifier regressions passed"
