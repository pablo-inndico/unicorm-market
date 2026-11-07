#!/usr/bin/env bash

set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
v2_root="$repo_root/versions/v2"

fail() {
  echo "Market-data integrity guard failed: $1" >&2
  exit 1
}

if [[ -n "$(git -C "$repo_root" status --porcelain -- versions/v1)" ]]; then
  fail "V1 is frozen but has working-tree changes"
fi

if rg -n 'depthUpdate|lastUpdateId|PRICE_FILTER|LOT_SIZE' \
  "$v2_root/crates" \
  --glob '!**/market-data-binance/**' \
  --glob '!**/*_spec.rs'; then
  fail "raw Binance payload vocabulary escaped the adapter"
fi

if rg -n 'view_depth[^\n]*(truncate|retain)|take\(self\.view_depth' \
  "$v2_root/crates/runtime-core/src" \
  --glob '!**/*_spec.rs'; then
  fail "operator view depth controls canonical retention"
fi

if rg -n 'format!\("\{[^}]*:\?\}"|payload_json:[^\n]*Debug' \
  "$v2_root/crates/market-dataset/src" \
  --glob '!**/*_spec.rs'; then
  fail "dataset payloads depend on Rust Debug text"
fi

if rg -n '\.price\s*==' \
  "$v2_root/crates/runtime-core/src" \
  --glob '!**/*_spec.rs'; then
  fail "floating-point price equality is used as market identity"
fi

if rg -n 'EvidenceAuthorityPolicy|\.classify\(' \
  "$v2_root/crates/console/src" \
  --glob '!**/*_spec.rs'; then
  fail "the read-only console owns evidence authority logic"
fi

for required in \
  "$v2_root/crates/market-data-binance/src/adapter_contract.rs" \
  "$v2_root/crates/market-data-binance/src/futures_failure.rs" \
  "$v2_root/crates/runtime-core/src/exact_grid.rs" \
  "$v2_root/crates/runtime-core/src/canonical_book.rs" \
  "$v2_root/crates/runtime-core/src/evidence_quality.rs" \
  "$v2_root/crates/runtime-service/src/evidence_loss.rs" \
  "$v2_root/crates/runtime-service/src/evidence_pipeline_overflow.rs" \
  "$v2_root/crates/runtime-service/src/market_worker_retirement.rs" \
  "$v2_root/crates/market-dataset/src/capture_run.rs" \
  "$v2_root/crates/market-dataset/src/recorder_admission.rs" \
  "$v2_root/crates/market-dataset/src/recorder_completion.rs" \
  "$v2_root/crates/market-dataset/src/recorder_worker_support.rs" \
  "$v2_root/crates/market-dataset/src/verification.rs"
do
  [[ -f "$required" ]] || fail "required integrity owner is missing: $required"
done

if rg -n 'RecorderLossLedger|losses\.lock\(' \
  "$v2_root/crates/market-dataset/src" \
  --glob '!**/*_spec.rs' \
  --glob '!**/observation/**'; then
  fail "recorder loss lineage uses a mutex or unbounded ledger"
fi

for companion_loss_owner in \
  "$v2_root/crates/market-dataset/src/observation/recorder_status.rs" \
  "$v2_root/crates/market-dataset/src/observation/rpi_depth/writer_state.rs"
do
  rg -q 'VecDeque::with_capacity' "$companion_loss_owner" \
    || fail "companion recorder loss lineage is not capacity bounded: $companion_loss_owner"
  rg -q 'losses\.try_lock\(' "$companion_loss_owner" \
    || fail "companion recorder admission can wait on loss lineage: $companion_loss_owner"
  rg -q 'lineage_overflow' "$companion_loss_owner" \
    || fail "companion recorder contention/overflow is not explicit: $companion_loss_owner"
done

rg -q 'RecorderCommand::Loss' \
  "$v2_root/crates/market-dataset/src/recorder_admission.rs" \
  || fail "recorder does not preserve generic handoff loss through its bounded lane"

rg -q 'RecorderCommand::ExactLoss' \
  "$v2_root/crates/market-dataset/src/recorder_admission.rs" \
  || fail "recorder does not admit exact upstream loss through reserved headroom"

rg -q 'try_record_exact_loss' \
  "$v2_root/crates/runtime-service/src/evidence_recorder.rs" \
  || fail "evidence overflow can advance without exact recorder admission"

rg -q 'try_record_exact_loss' \
  "$v2_root/crates/runtime-service/src/evidence_pipeline_worker.rs" \
  || fail "an attributed evidence loss can bypass exact recorder admission"

rg -q 'applied: &mut u64' \
  "$v2_root/crates/runtime-service/src/evidence_pipeline_overflow.rs" \
  || fail "authority loss watermark is missing"

rg -q 'recorded: &mut u64' \
  "$v2_root/crates/runtime-service/src/evidence_pipeline_overflow.rs" \
  || fail "persistence loss watermark is missing"

rg -q 'verified_completion' \
  "$v2_root/crates/market-dataset/src/capture_run.rs" \
  || fail "capture completion is not verified from marker content"

rg -q 'loss_lineage_overflows' \
  "$v2_root/crates/market-data-binance/src/adapter_contract.rs" \
  || fail "adapter loss-lane overflow is not an explicit contract fact"

if rg -n 'public_adapter\s*=\s*None' \
  "$v2_root/crates/runtime-service/src" \
  --glob '!**/*_spec.rs'; then
  fail "depth adapter teardown bypasses asynchronous loss-lineage retirement"
fi

rg -q 'ACTIVE_CAPTURE_MARKER' \
  "$v2_root/crates/market-dataset/src/capture_run.rs" \
  || fail "capture completion lacks a fail-closed active sentinel"

rg -q 'verify_capture_run\(path\)\.complete' \
  "$v2_root/crates/market-dataset/src/recorder_storage.rs" \
  || fail "retention can delete a replay-incomplete capture"

rg -q 'SourceGenerationClock' \
  "$v2_root/crates/runtime-service/src/market_adapter_control.rs" \
  || fail "overlapping depth adapters do not share generation authority"

rg -q 'worker_disconnected\(&status\)' \
  "$v2_root/crates/runtime-service/src/market_worker_retirement.rs" \
  || fail "retired adapters do not terminate from explicit disconnect status"

rg -q 'target\.as_deref\(\) == Some\(root\)' \
  "$v2_root/crates/market-dataset/src/recorder_completion.rs" \
  || fail "completion failpoint can be consumed by an unrelated run"

echo "V2 market-data integrity boundaries passed"
