#!/usr/bin/env bash

set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
v2_root="$repo_root/versions/v2"
expected_v1_tree="bc95485e170df8c828946120060190d889c30206"

fail() {
  echo "Roadmap 5E architecture guard failed: $1" >&2
  exit 1
}

v1_entry="$(git -C "$repo_root" ls-tree HEAD -- versions/v1)"
if [[ -n "$v1_entry" ]]; then
  actual_v1_tree="$(git -C "$repo_root" rev-parse HEAD:versions/v1)"
  [[ "$actual_v1_tree" == "$expected_v1_tree" ]] \
    || fail "the committed V1 tree changed ($actual_v1_tree)"
else
  # Consolidated main omits V1. Freeze its pre-edit filesystem contents explicitly;
  # this does not assert equivalence to the unavailable historical Git object.
  python3 - "$repo_root" "027cd4b9b40a492f08a7178d1bb1afae2a428e361c8d4f97568180567acdd109" <<'PY'
import hashlib
import sys
from pathlib import Path

root = Path(sys.argv[1])
frozen = root / "versions/v1"
if frozen.is_symlink() or not frozen.is_dir():
    raise SystemExit("V1 filesystem baseline requires the original directory")
digest = hashlib.sha256()
for path in sorted(frozen.rglob("*")):
    if path.is_symlink():
        raise SystemExit("V1 filesystem baseline refuses symbolic links")
    if path.is_file():
        digest.update(path.relative_to(root).as_posix().encode())
        digest.update(b"\0")
        digest.update(hashlib.sha256(path.read_bytes()).digest())
    elif not path.is_dir():
        raise SystemExit("V1 filesystem baseline refuses special files")
if digest.hexdigest() != sys.argv[2]:
    raise SystemExit("V1 filesystem contents changed from the pre-edit baseline")
print("V1 filesystem baseline unchanged; historical Git equivalence unavailable")
PY
fi

[[ -z "$(git -C "$repo_root" status --porcelain -- versions/v1)" ]] \
  || fail "V1 has working-tree changes"

runtime_manifest="$v2_root/crates/runtime-core/Cargo.toml"
if rg -n 'v2-market-observation|v2-market-data-binance|v2-market-dataset|v2-runtime-service|v2-console' \
  "$runtime_manifest"; then
  fail "runtime-core depends on an adapter, dataset, service, console, or observation extension"
fi

if rg -n -P '\b(v2_market_observation|ObservationSnapshot|ProviderSampleIdentity|DataClass)\b' \
  "$v2_root/crates/runtime-core/src/coordinator.rs" \
  "$v2_root/crates/runtime-core/src/session_runtime.rs" \
  "$v2_root/crates/runtime-core/src/market.rs" \
  "$v2_root/crates/runtime-core/src/evidence_stage.rs"; then
  fail "the stable canonical or evidence kernel imports Roadmap 5E contracts"
fi

if rg -n 'observation_samplers|SampledWorker|HistoricalOpenInterest' \
  "$v2_root/crates/market-data-binance/src/open_interest.rs"; then
  fail "the frozen open-interest poller was migrated into Roadmap 5E infrastructure"
fi

if rg -n 'MarketFamilyIdentity|NonRpiQuantity|RpiInclusiveDepth|ProviderPositioning' \
  "$v2_root/crates/market-data-binance/src/parsing.rs"; then
  fail "new observation semantics were forced into the frozen parser"
fi

if rg -n 'ObservationRecord|ObservationRecorder|ObservationSegment' \
  "$v2_root/crates/market-dataset/src/recorder.rs" \
  "$v2_root/crates/market-dataset/src/semantic_replay.rs"; then
  fail "the existing recorder or schema 2/3 replay depends on companion observation storage"
fi

observation_manifest="$v2_root/crates/market-observation/Cargo.toml"
if [[ -f "$observation_manifest" ]]; then
  if rg -n 'v2-market-data-binance|v2-market-dataset|v2-runtime-service|v2-console|reqwest|tungstenite|rusqlite|parquet' \
    "$observation_manifest"; then
    fail "the pure observation crate depends on I/O, storage, service, or presentation"
  fi
  if rg -n 'depthUpdate|markPriceUpdate|forceOrder|openInterest|serde_json::Value|reqwest|tungstenite' \
    "$v2_root/crates/market-observation/src"; then
    fail "provider payload or I/O vocabulary escaped into pure observation contracts"
  fi
  if rg -n '\b(reqwest|tungstenite|tokio|std::net|TcpStream|UdpSocket)\b' \
    "$v2_root/crates/market-observation/src"; then
    fail "a pure observation reducer or contract performs adapter or network work"
  fi
  if rg -n -P 'pub\s+\w*(unit|identity|family|class|formula|route)\w*\s*:\s*String\b' \
    "$v2_root/crates/market-observation/src"; then
    fail "observation semantics use an arbitrary string instead of a closed typed identity"
  fi
fi

if rg -n 'depthUpdate|markPriceUpdate|forceOrder|openInterest|longShortRatio' \
  "$v2_root/crates/runtime-service/src/observation_pipeline" \
  "$v2_root/crates/market-dataset/src/observation" \
  "$v2_root/crates/console/src/observation_view"; then
  fail "a Binance payload escaped its adapter boundary"
fi

if rg -n '\b(10_000|10000)[._]?(0)?\b|MetricIdentity::new|BoundedReducer' \
  "$v2_root/crates/console/src/observation_view"; then
  fail "the console calculates an observation formula instead of rendering snapshot truth"
fi

if rg -n '\.(lock|read|write)\(' \
  "$v2_root/crates/runtime-service/src/observation_pipeline/ingress.rs" \
  "$v2_root/crates/runtime-service/src/observation_pipeline/status.rs" \
  | rg -v 'observation cache test lock'; then
  fail "the observation admission or status path contains a blocking lock read"
fi

[[ -f "$v2_root/contracts/market-observation-change-manifest.md" ]] \
  || fail "the mandatory source-slice manifest template is missing"
[[ -f "$v2_root/contracts/market-observation-manifest-register.md" ]] \
  || fail "the source-slice manifest register is missing"

require_approved_manifest() {
  local source_path="$1"
  local manifest_path="$2"
  if [[ -e "$source_path" ]]; then
    [[ -f "$manifest_path" ]] \
      || fail "source work exists without its declared manifest: $source_path"
    rg -q '^\- Status: `APPROVED`$' "$manifest_path" \
      || fail "source work exists without an approved manifest: $source_path"
  fi
}

manifest_root="$v2_root/contracts/manifests"
require_approved_manifest \
  "$v2_root/crates/market-data-binance/src/positioning.rs" \
  "$manifest_root/roadmap-5e-slice-f1.md"
require_approved_manifest \
  "$v2_root/crates/market-data-binance/src/positioning" \
  "$manifest_root/roadmap-5e-slice-f1.md"
require_approved_manifest \
  "$v2_root/crates/market-data-binance/src/liquidation.rs" \
  "$manifest_root/roadmap-5e-slice-e.md"
require_approved_manifest \
  "$v2_root/crates/market-observation/src/liquidation.rs" \
  "$manifest_root/roadmap-5e-slice-e.md"
require_approved_manifest \
  "$v2_root/crates/market-data-binance/src/observation_sources" \
  "$manifest_root/roadmap-5e-slice-b.md"
require_approved_manifest \
  "$v2_root/crates/market-data-binance/src/open_interest_observation.rs" \
  "$manifest_root/roadmap-5e-slice-d.md"
require_approved_manifest \
  "$v2_root/crates/market-data-binance/src/observation_samplers" \
  "$manifest_root/roadmap-5e-slice-c.md"
require_approved_manifest \
  "$v2_root/crates/runtime-service/src/observation_pipeline" \
  "$manifest_root/roadmap-5e-seam.md"
require_approved_manifest \
  "$v2_root/crates/market-dataset/src/observation" \
  "$manifest_root/roadmap-5e-seam.md"
require_approved_manifest \
  "$v2_root/crates/console/src/observation_view" \
  "$manifest_root/roadmap-5e-seam.md"

echo "Roadmap 5E stable-kernel and additive-extension boundaries passed"
