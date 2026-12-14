#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
source_root="$root/versions/v2/crates"
core_root="$root/versions/v2/crates/runtime-core"
if rg -n 'solid-js|@tauri-apps|tauri|React|react-dom|ratatui|crossterm' "$core_root"; then
  echo "V2 architecture violation: forbidden UI dependency found" >&2
  exit 1
fi
if rg -n 'versions/v1' "$source_root"; then
  echo "V2 architecture violation: V2 implementation references frozen V1" >&2
  exit 1
fi
if rg -n 'binance|sqlite|parquet|tauri|solid-js|react' "$core_root" --glob 'Cargo.toml' --glob '*.rs'; then
  echo "V2 architecture violation: runtime core owns an external adapter or UI dependency" >&2
  exit 1
fi
"$root/versions/v2/scripts/check-measurement-units.sh"
"$root/versions/v2/scripts/check-roadmap-5e-boundaries.sh"
"$root/versions/v2/scripts/check-book-analysis-boundary.sh"
echo "V2 architecture boundaries passed"
