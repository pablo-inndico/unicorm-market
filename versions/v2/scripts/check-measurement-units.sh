#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
source_root="$repo_root/versions/v2/crates"

fail() {
  echo "V2 measurement-unit violation: $1" >&2
  exit 1
}

if rg -n 'pub\s+unit:\s+String' "$source_root" --glob '*.rs' --glob '!**/*spec.rs'; then
  fail "free-form public unit text is forbidden"
fi

ambiguous_public="$({
  rg -n '^\s*pub\s+[a-zA-Z0-9_]+:\s+(Option<)?f64' "$source_root" \
    --glob '*.rs' --glob '!**/*spec.rs' || true
} | rg -v 'evidence_contract\.rs:.*pub value: Option<f64>' || true)"
if [[ -n "$ambiguous_public" ]]; then
  echo "$ambiguous_public"
  fail "public f64 fields require a semantic measurement alias"
fi

duplicate_conversions="$({
  rg -n '(saturating_mul\(1_000\)|saturating_mul\(1_000_000\)|\* 10_000\.0|/ 1_000_000\.0|/ 1_000\b|/ 100\.0|\* 100\.0)' \
    "$source_root" --glob '*.rs' --glob '!**/*spec.rs' --glob '!**/measurement.rs' || true
})"
if [[ -n "$duplicate_conversions" ]]; then
  echo "$duplicate_conversions"
  fail "unit scale arithmetic must use the shared measurement module"
fi

internal_legacy_temporal_fields="$({
  rg -n '^\s*(pub(\([^)]*\))?\s+)?[a-zA-Z0-9_]+_(secs|ms)\s*:' \
    "$source_root" --glob '*.rs' --glob '!**/*spec.rs' \
    --glob '!**/settings/legacy_v5.rs' || true
})"
if [[ -n "$internal_legacy_temporal_fields" ]]; then
  echo "$internal_legacy_temporal_fields"
  fail "internal temporal fields must be canonical microseconds; legacy provider units belong only at an explicit boundary"
fi

settings_side_conversions="$({
  rg -n '\b(seconds_to_micros|millis_to_micros|micros_to_seconds|micros_to_millis_floor)\b' \
    "$source_root/runtime-core/src/settings.rs" \
    "$source_root/runtime-core/src/horizon.rs" \
    "$source_root/runtime-core/src/context.rs" \
    "$source_root/runtime-core/src/session_runtime.rs" \
    "$source_root/runtime-service/src" \
    --glob '*.rs' --glob '!**/*spec.rs' || true
})"
if [[ -n "$settings_side_conversions" ]]; then
  echo "$settings_side_conversions"
  fail "settings consumers must read canonical snapshot units without converting them"
fi

echo "V2 measurement-unit contract passed"
