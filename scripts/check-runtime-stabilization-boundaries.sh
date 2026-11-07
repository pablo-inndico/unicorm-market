#!/usr/bin/env bash

set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
violations=0

check_limit() {
  local relative_path="$1"
  local ceiling="$2"
  local note="$3"
  local absolute_path="$repo_root/$relative_path"
  local line_count

  if [[ ! -f "$absolute_path" ]]; then
    echo "Missing runtime-stabilization boundary target: $relative_path" >&2
    violations=1
    return
  fi

  line_count="$(wc -l < "$absolute_path" | tr -d ' ')"
  if (( line_count > ceiling )); then
    echo "Hot-path file exceeds runtime-stabilization ceiling: $relative_path (${line_count} > ${ceiling})" >&2
    echo "  reason: $note" >&2
    violations=1
    return
  fi

  echo "OK  $relative_path (${line_count}/${ceiling})"
}

check_limit "versions/v1/crates/realtime-runtime/src/runtime/projection.rs" 700 \
  "Projection orchestration must extract per-surface work into runtime/projection/* before growing again."
check_limit "versions/v1/crates/realtime-runtime/src/runtime/runner.rs" 300 \
  "Publication and audit support must keep extracting focused helpers instead of enlarging the runner further."
check_limit "versions/v1/crates/risk/src/entry_timing.rs" 1550 \
  "Entry search must keep bounded-search helpers explicit instead of adding more branches to one file."
check_limit "versions/v1/crates/sqlite-adapter/src/staged_entry_validation.rs" 625 \
  "Selected-schedule analytics must split new report families instead of enlarging the existing staged validation reader."
check_limit "versions/v1/crates/realtime-runtime/src/view.rs" 540 \
  "Runtime view contracts must stay additive and move new view families into focused helpers when they grow."
check_limit "versions/v1/apps/desktop/src/contracts/backend-view.ts" 575 \
  "Desktop backend contracts must stay stable; new large surface families require extracted contract helpers."
check_limit "versions/v1/apps/desktop/src/data/live-view.ts" 725 \
  "Live-view mapping must keep pushing surface-specific logic into focused modules."
check_limit "versions/v1/apps/desktop/src/data/entry-timing.ts" 260 \
  "Entry-timing normalization must stay separate from the general live-view mapper."

check_limit "versions/v2/crates/market-data-binance/src/futures_worker.rs" 300 \
  "V2 transport and recovery orchestration must remain bounded and separate from canonical truth."
check_limit "versions/v2/crates/runtime-core/src/canonical_book.rs" 300 \
  "V2 exact-book admission must extract helpers before adding protocol or projection behavior."
check_limit "versions/v2/crates/runtime-service/src/evidence_pipeline.rs" 300 \
  "V2 evidence handoff must remain bounded and separate from persistence and presentation."
check_limit "versions/v2/crates/market-dataset/src/recorder.rs" 300 \
  "V2 dataset handoff must keep storage, status, and semantic replay in focused modules."
check_limit "versions/v2/crates/console/src/tui.rs" 550 \
  "The legacy-sized V2 Ratatui shell is frozen; new panels and projections require extraction."

if (( violations != 0 )); then
  exit 1
fi

echo "Runtime-stabilization hot-path boundaries are within the frozen ceilings."
