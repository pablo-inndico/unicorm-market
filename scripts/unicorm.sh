#!/usr/bin/env bash

set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
desktop_dir="$repo_root/apps/desktop"

usage() {
  cat <<'EOF'
Usage: ./scripts/unicorm.sh <command>

Commands:
  ui             Start the native Tauri app with Binance public-market runtime.
  web            Start the browser-only UI preview on http://localhost:4173.
  setup-ui       Install deterministic desktop dependencies from package-lock.json.
  check-rust     Run Rust formatting, lint, build, and test checks.
  test-rust      Run Rust tests.
  test-ui        Run desktop UI tests.
  check-desktop  Compile-check the Tauri desktop shell.
  build-ui       Type-check and build the desktop UI.
  build-desktop  Build the native Tauri desktop application bundle.
  test-research  Run research pipeline tests.
  verify         Run all repository checks, UI tests/build, and research tests.
  status         Show the available runtime capabilities.
  runtime        Start the native public-market runtime.
  help           Show this help text.

The native desktop app connects to Binance Futures public WebSocket data and
runs Shadow Simulation only. It never submits a live exchange order.
EOF
}

require_command() {
  local command_name="$1"

  if ! command -v "$command_name" >/dev/null 2>&1; then
    echo "Required command is unavailable: $command_name" >&2
    exit 1
  fi
}

setup_ui() {
  require_command npm
  (cd "$desktop_dir" && npm ci)
}

ensure_ui_dependencies() {
  if [[ ! -d "$desktop_dir/node_modules" ]]; then
    echo "Desktop dependencies are missing; installing them from package-lock.json."
    setup_ui
  fi
}

run_ui_command() {
  local npm_script="$1"

  require_command npm
  ensure_ui_dependencies
  (cd "$desktop_dir" && npm run "$npm_script")
}

run_research_tests() {
  require_command python3
  (
    cd "$repo_root"
    python3 -m unittest discover -s research/tests -p 'test_*.py' -v
  )
}

check_desktop_shell() {
  require_command cargo
  (
    cd "$desktop_dir"
    cargo check --manifest-path src-tauri/Cargo.toml
  )
}

start_web_demo() {
  require_command npm
  ensure_ui_dependencies
  echo "Starting the browser-only UI preview at http://localhost:4173"
  echo "The Binance runtime is available only inside the native Tauri shell."
  (
    cd "$desktop_dir"
    exec npm run dev
  )
}

start_desktop_app() {
  require_command npm
  ensure_ui_dependencies
  echo "Starting the native Tauri desktop app with Binance public data in Shadow mode."
  (
    cd "$desktop_dir"
    exec npm run tauri:dev
  )
}

show_status() {
  cat <<'EOF'
Available now:
  - Native Tauri app with Binance Futures public data: ./scripts/unicorm.sh ui
  - Public data -> features -> intelligence -> risk -> decision -> Shadow Simulation runtime
  - Browser-only UI preview: ./scripts/unicorm.sh web
  - Rust, desktop, and research verification: ./scripts/unicorm.sh verify

Intentionally unavailable:
  - Live execution and exchange order submission
EOF
}

command_name="${1:-help}"

case "$command_name" in
  ui)
    start_desktop_app
    ;;
  web)
    start_web_demo
    ;;
  setup-ui)
    setup_ui
    ;;
  check-rust)
    "$repo_root/scripts/run-rust-checks.sh" all
    ;;
  test-rust)
    "$repo_root/scripts/run-rust-checks.sh" test
    ;;
  test-ui)
    run_ui_command test
    ;;
  check-desktop)
    check_desktop_shell
    ;;
  build-ui)
    run_ui_command build
    ;;
  build-desktop)
    run_ui_command tauri:build
    ;;
  test-research)
    run_research_tests
    ;;
  verify)
    "$repo_root/scripts/run-rust-checks.sh" all
    check_desktop_shell
    run_ui_command check
    run_ui_command test
    run_ui_command build
    run_research_tests
    ;;
  status)
    show_status
    ;;
  runtime)
    start_desktop_app
    ;;
  help|-h|--help)
    usage
    ;;
  *)
    echo "Unknown command: $command_name" >&2
    usage >&2
    exit 2
    ;;
esac
