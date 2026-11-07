#!/usr/bin/env bash

set -euo pipefail
repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
mode="${1:-all}"

run() {
  echo
  echo "==> $*"
  "$@"
}
run_in_desktop() {
  echo
  echo "==> (apps/desktop) $*"
  (
    cd "$repo_root/apps/desktop"
    "$@"
  )
}

run_parser_slice() {
  run "$repo_root/scripts/check-runtime-stabilization-slice.sh" \
    "versions/v1/crates/realtime-runtime/src/payload.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/ingest.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/external_work.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/depth_recovery.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/depth_recovery/bridge.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/tests/parse_candidate.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/tests/parse_corpus.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/tests/depth_recovery.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/tests/depth_recovery/support.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/tests/external_workers.rs"
  run cargo test -p realtime-runtime parse_candidate --lib
  run cargo test -p realtime-runtime parse_corpus --lib
  run cargo test -p realtime-runtime depth_recovery --lib
  run cargo test -p realtime-runtime external_workers --lib
}

run_projection_slice() {
  run "$repo_root/scripts/check-runtime-stabilization-slice.sh" \
    "versions/v1/crates/realtime-runtime/src/runtime/projection.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/projection/entry_timing.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/projection/market_belief.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/projection/risk_execution.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/projection/telemetry.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/runner.rs" \
    "versions/v1/crates/realtime-runtime/src/view.rs" \
    "versions/v1/crates/realtime-runtime/src/live_diagnostic.rs" \
    "versions/v1/crates/realtime-runtime/src/live_diagnostic/gating.rs" \
    "versions/v1/crates/realtime-runtime/src/live_diagnostic/pressure.rs" \
    "versions/v1/crates/realtime-runtime/src/live_diagnostic/tests.rs" \
    "versions/v1/crates/realtime-runtime/src/view/test_support.rs"
  run cargo test -p realtime-runtime canonical_replay --lib
  run cargo test -p realtime-runtime runtime::runner::tests::publication::inherit_surface_revisions_reuses_unchanged_large_surfaces --lib
  run cargo test -p realtime-runtime live_diagnostic --lib
}

run_entry_slice() {
  run "$repo_root/scripts/check-runtime-stabilization-slice.sh" \
    "versions/v1/crates/risk/src/entry_timing.rs"
  run cargo test -p risk entry_timing --lib
}

run_persistence_slice() {
  run "$repo_root/scripts/check-runtime-stabilization-slice.sh" \
    "versions/v1/crates/domain/src/shadow_evidence.rs" \
    "versions/v1/crates/domain/src/shadow_evidence/coverage.rs" \
    "versions/v1/crates/domain/src/shadow_evidence/report.rs" \
    "versions/v1/crates/domain/src/shadow_evidence/types.rs" \
    "versions/v1/crates/sqlite-adapter/src/shadow_evidence.rs" \
    "versions/v1/crates/sqlite-adapter/src/shadow_evidence_aggregation.rs" \
    "versions/v1/crates/sqlite-adapter/src/shadow_evidence_capture.rs" \
    "versions/v1/crates/sqlite-adapter/src/shadow_evidence_capture_support.rs" \
    "versions/v1/crates/sqlite-adapter/src/shadow_evidence_cli.rs" \
    "versions/v1/crates/sqlite-adapter/src/shadow_evidence_health.rs" \
    "versions/v1/crates/sqlite-adapter/src/shadow_evidence_report.rs" \
    "versions/v1/crates/sqlite-adapter/src/shadow_evidence_report_json.rs" \
    "versions/v1/crates/sqlite-adapter/src/shadow_evidence_report_support.rs" \
    "versions/v1/crates/sqlite-adapter/src/shadow_evidence_replay.rs" \
    "versions/v1/crates/sqlite-adapter/src/records/shadow_evidence.rs" \
    "versions/v1/crates/sqlite-adapter/src/migrations.rs" \
    "versions/v1/crates/sqlite-adapter/src/shadow_evidence_tests.rs" \
    "versions/v1/crates/sqlite-adapter/examples/shadow-evidence-baseline.rs" \
    "versions/v1/crates/sqlite-adapter/src/staged_entry_validation.rs" \
    "versions/v1/crates/sqlite-adapter/src/records/timing.rs" \
    "versions/v1/crates/sqlite-adapter/src/forward_replay.rs" \
    "versions/v1/crates/sqlite-adapter/src/forward_replay_diagnostics.rs" \
    "versions/v1/crates/sqlite-adapter/src/forward_replay_tests.rs" \
    "versions/v1/crates/sqlite-adapter/src/rollout_gate.rs" \
    "versions/v1/crates/sqlite-adapter/src/runtime_rollout_calibration.rs" \
    "versions/v1/crates/sqlite-adapter/src/runtime_rollout_fill_calibration.rs" \
    "versions/v1/crates/sqlite-adapter/src/runtime_rollout_forecast_rows.rs" \
    "versions/v1/crates/sqlite-adapter/src/runtime_rollout_forecast_calibration.rs" \
    "versions/v1/crates/sqlite-adapter/src/runtime_rollout_calibration_rows.rs" \
    "versions/v1/crates/sqlite-adapter/src/runtime_rollout_calibration_tests.rs" \
    "versions/v1/crates/sqlite-adapter/src/runtime_rollout_validation.rs" \
    "versions/v1/crates/sqlite-adapter/src/runtime_rollout_validation_tests.rs" \
    "versions/v1/crates/sqlite-adapter/src/schema_introspection.rs" \
    "versions/v1/crates/sqlite-adapter/examples/latest-forward-replay.rs" \
    "versions/v1/crates/sqlite-adapter/examples/runtime-rollout-validation.rs" \
    "versions/v1/crates/sqlite-adapter/src/lib.rs" \
    "versions/v1/crates/realtime-runtime/src/audit.rs" \
    "versions/v1/crates/realtime-runtime/src/audit_outbox.rs" \
    "versions/v1/crates/realtime-runtime/src/session_health.rs" \
    "versions/v1/crates/realtime-runtime/src/session_health_tests.rs" \
    "versions/v1/crates/realtime-runtime/examples/bounded-shadow-session.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/tests/parent_plan_replay.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/tests/mod.rs" \
    "migrations/sqlite/0012_shadow_evidence_baseline.sql" \
    "migrations/sqlite/0013_shadow_session_configuration.sql"
  run cargo test -p domain shadow_evidence --lib
  run cargo test -p sqlite-adapter shadow_evidence --lib
  run cargo test -p realtime-runtime session_health --lib
  run cargo test -p sqlite-adapter staged_entry_validation --lib
  run cargo test -p sqlite-adapter forward_replay --lib
  run cargo test -p sqlite-adapter runtime_rollout_calibration --lib
  run cargo test -p sqlite-adapter runtime_rollout_validation --lib
  run cargo test -p realtime-runtime parent_plan_replay --lib
}

run_parent_economics_slice() {
  run "$repo_root/scripts/check-runtime-stabilization-slice.sh" \
    "versions/v1/crates/domain/src/parent_economics_diagnostic/mod.rs" \
    "versions/v1/crates/domain/src/parent_economics_diagnostic/aggregate.rs" \
    "versions/v1/crates/domain/src/parent_economics_diagnostic/classification.rs" \
    "versions/v1/crates/domain/src/parent_economics_diagnostic/formula.rs" \
    "versions/v1/crates/domain/src/parent_economics_diagnostic/manifest.rs" \
    "versions/v1/crates/domain/src/parent_economics_diagnostic/report.rs" \
    "versions/v1/crates/domain/src/parent_economics_diagnostic/types.rs" \
    "versions/v1/crates/domain/src/parent_economics_diagnostic_tests.rs" \
    "versions/v1/crates/domain/src/barrier.rs" \
    "versions/v1/crates/domain/src/parent_plan_reconciliation.rs" \
    "versions/v1/crates/intelligence/src/barrier_forecast.rs" \
    "versions/v1/crates/intelligence/src/engine.rs" \
    "versions/v1/crates/intelligence/src/engine_test_support.rs" \
    "versions/v1/crates/intelligence/src/engine_tests.rs" \
    "versions/v1/crates/intelligence/src/lib.rs" \
    "versions/v1/crates/risk/src/dynamic_barrier.rs" \
    "versions/v1/crates/risk/src/dynamic_barrier/candidate.rs" \
    "versions/v1/crates/risk/src/dynamic_barrier/economics.rs" \
    "versions/v1/crates/risk/src/dynamic_barrier/frame.rs" \
    "versions/v1/crates/risk/src/dynamic_barrier/geometry.rs" \
    "versions/v1/crates/risk/src/dynamic_barrier/probability.rs" \
    "versions/v1/crates/risk/src/dynamic_barrier/selection.rs" \
    "versions/v1/crates/risk/src/dynamic_barrier/tests.rs" \
    "versions/v1/crates/risk/src/dynamic_barrier_tests.rs" \
    "versions/v1/crates/risk/src/parent_plan_reconciliation.rs" \
    "versions/v1/crates/risk/src/parent_plan_reconciliation_tests.rs" \
    "versions/v1/crates/realtime-runtime/src/parent_plan_configuration.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/forecast_composition.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/trading/entry_plan.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/trading/evaluation.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/trading/support.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/trading/support/margin.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/trading/support/provenance.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/trading/support/timing.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/trading/support/wait_model.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/trading/tests.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/trading/tests/fixtures.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/trading/tests/lifecycle.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/trading/tests/planning.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/trading/tests/semantics.rs" \
    "versions/v1/crates/realtime-runtime/src/runtime/trading/tests/transitions.rs" \
    "versions/v1/crates/sqlite-adapter/src/migration_parent_economics.rs" \
    "versions/v1/crates/sqlite-adapter/src/parent_economics_cli.rs" \
    "versions/v1/crates/sqlite-adapter/src/parent_economics_cli_tests.rs" \
    "versions/v1/crates/sqlite-adapter/src/parent_economics_records.rs" \
    "versions/v1/crates/sqlite-adapter/src/parent_economics_repository.rs" \
    "versions/v1/crates/sqlite-adapter/src/parent_economics_repository_support.rs" \
    "versions/v1/crates/sqlite-adapter/src/parent_economics_repository_tests.rs" \
    "versions/v1/crates/sqlite-adapter/src/parent_economics_resolution.rs" \
    "versions/v1/crates/sqlite-adapter/src/parent_economics_runner.rs" \
    "versions/v1/crates/sqlite-adapter/src/parent_economics_runner_tests.rs" \
    "versions/v1/crates/sqlite-adapter/src/parent_economics_source.rs" \
    "versions/v1/crates/sqlite-adapter/src/parent_economics_source_tests.rs" \
    "versions/v1/crates/sqlite-adapter/src/parent_plan_reconciliation_codec.rs" \
    "versions/v1/crates/sqlite-adapter/examples/parent-economics-diagnostic.rs" \
    "migrations/sqlite/0017_parent_plan_economics_diagnostic.sql"
  run cargo test -p domain parent_economics --lib --release
  run cargo test -p intelligence --lib --release
  run cargo test -p risk dynamic_barrier --lib --release
  run cargo test -p risk parent_plan_reconciliation --lib --release
  run cargo test -p sqlite-adapter parent_economics --lib --release
  run cargo test -p realtime-runtime parent_plan_configuration --lib --release
  run cargo test -p realtime-runtime runtime::trading --lib --release
}

run_entry_eligibility_slice() {
  run "$repo_root/scripts/run-entry-eligibility-validation.sh"
}

run_reconciled_campaign_slice() {
  run "$repo_root/scripts/check-runtime-stabilization-slice.sh" \
    --allow-cross-family "bounded Shadow evidence plus offline parent-economics composition" \
    "versions/v1/crates/domain/src/reconciled_campaign_evidence.rs" \
    "versions/v1/crates/domain/src/reconciled_campaign_evidence/gates.rs" \
    "versions/v1/crates/domain/src/reconciled_campaign_evidence_tests.rs" \
    "versions/v1/crates/domain/src/shadow_campaign/aggregate.rs" \
    "versions/v1/crates/domain/src/shadow_campaign/types.rs" \
    "versions/v1/crates/domain/src/shadow_evidence/report.rs" \
    "versions/v1/crates/sqlite-adapter/src/parent_economics_coverage.rs" \
    "versions/v1/crates/sqlite-adapter/src/parent_economics_source.rs" \
    "versions/v1/crates/sqlite-adapter/src/reconciled_campaign_manifest.rs" \
    "versions/v1/crates/sqlite-adapter/src/reconciled_campaign_manifest_tests.rs" \
    "versions/v1/crates/sqlite-adapter/src/reconciled_campaign_repository_tests.rs" \
    "versions/v1/crates/sqlite-adapter/src/shadow_campaign_evidence.rs" \
    "versions/v1/crates/sqlite-adapter/src/shadow_evidence_report.rs" \
    "versions/v1/crates/sqlite-adapter/src/shadow_evidence_report_json.rs" \
    "versions/v1/crates/realtime-runtime/src/reconciled_campaign_local.rs" \
    "versions/v1/crates/realtime-runtime/src/shadow_campaign_boundary_tests.rs" \
    "versions/v1/crates/realtime-runtime/src/shadow_campaign_orchestration_tests.rs" \
    "versions/v1/crates/realtime-runtime/examples/phase3-shadow-campaign.rs"
  run cargo test -p domain reconciled_campaign --lib
  run cargo test -p sqlite-adapter reconciliation_coverage --lib
  run cargo test -p sqlite-adapter reconciled_campaign --lib
  run cargo test -p realtime-runtime shadow_campaign --lib
}

run_desktop_slice() {
  run "$repo_root/scripts/check-runtime-stabilization-slice.sh" \
    "apps/desktop/src/App.tsx" \
    "apps/desktop/src/data/shadow-evidence.ts" \
    "apps/desktop/src/data/campaign-status.ts" \
    "apps/desktop/src/data/shadow-evidence.test.ts" \
    "apps/desktop/src/components/shadow-evidence-layout.test.ts" \
    "apps/desktop/src/pages/EvidencePage.tsx" \
    "apps/desktop/src/data/live-view.ts" \
    "apps/desktop/src/data/live-view-contract.ts" \
    "apps/desktop/src/data/live-view-helpers.ts" \
    "apps/desktop/src/data/live-view-settings.ts" \
    "apps/desktop/src/data/initial-live-view.ts" \
    "apps/desktop/src/data/entry-timing.ts" \
    "apps/desktop/src/contracts/backend-view.ts" \
    "apps/desktop/src/contracts/backend-view.test.ts" \
    "apps/desktop/src/components/ConnectionStrip.tsx" \
    "apps/desktop/src/components/RuntimeLatencyPanel.tsx" \
    "apps/desktop/src-tauri/src/lib.rs" \
    "apps/desktop/src-tauri/src/lib_tests.rs" \
    "apps/desktop/src-tauri/src/campaign_status.rs" \
    "apps/desktop/src-tauri/src/live_diagnostic.rs" \
    "apps/desktop/src-tauri/src/shadow_evidence.rs" \
    "apps/desktop/src-tauri/src/shadow_evidence_tests.rs"
  run_in_desktop npm run check
  run_in_desktop npm test -- src/contracts/backend-view.test.ts
  run cargo test --manifest-path "$repo_root/apps/desktop/src-tauri/Cargo.toml" live_diagnostic
  run cargo test --manifest-path "$repo_root/apps/desktop/src-tauri/Cargo.toml" shadow_evidence
  run cargo test --manifest-path "$repo_root/apps/desktop/src-tauri/Cargo.toml" campaign_status
}

run_local_diagnostic_slice() {
  run "$repo_root/scripts/check-runtime-stabilization-slice.sh" \
    --allow-cross-family "shared live diagnostic contract plus read-only MCP adapter" \
    "versions/v1/crates/operator-live-diagnostics/src/contract.rs" \
    "versions/v1/crates/operator-live-diagnostics/src/io.rs" \
    "versions/v1/crates/operator-live-diagnostics/src/lib.rs" \
    "versions/v1/crates/operator-live-diagnostics/src/path.rs" \
    "versions/v1/crates/operator-live-diagnostics-mcp/src/main.rs" \
    "versions/v1/crates/operator-live-diagnostics-mcp/src/protocol.rs" \
    "versions/v1/crates/operator-live-diagnostics-mcp/src/server.rs" \
    "versions/v1/crates/operator-live-diagnostics-mcp/src/server/tool.rs"
  run cargo test -p operator-live-diagnostics
  run cargo test -p operator-live-diagnostics-mcp
}

run_release_profiles() {
  run cargo test -p realtime-runtime profiles_direct_typed_envelope_candidate_against_reference_parse_path --release -- --ignored --nocapture
  run cargo test -p realtime-runtime profiles_representative_release_runtime_workload --release -- --ignored --nocapture
  run cargo test -p realtime-runtime profiles_fifteen_minute_runtime_warmup_with_live_risk_path --release -- --ignored --nocapture
}

case "$mode" in
  boundaries)
    run "$repo_root/scripts/check-runtime-stabilization-boundaries.sh"
    ;;
  parser)
    run "$repo_root/scripts/check-runtime-stabilization-boundaries.sh"
    run_parser_slice
    ;;
  projection)
    run "$repo_root/scripts/check-runtime-stabilization-boundaries.sh"
    run_projection_slice
    ;;
  entry)
    run "$repo_root/scripts/check-runtime-stabilization-boundaries.sh"
    run_entry_slice
    ;;
  persistence)
    run "$repo_root/scripts/check-runtime-stabilization-boundaries.sh"
    run_persistence_slice
    ;;
  parent_economics)
    run "$repo_root/scripts/check-runtime-stabilization-boundaries.sh"
    run_parent_economics_slice
    ;;
  entry_eligibility)
    run "$repo_root/scripts/check-runtime-stabilization-boundaries.sh"
    run_entry_eligibility_slice
    ;;
  opportunity_objective)
    run "$repo_root/scripts/check-runtime-stabilization-boundaries.sh"
    run "$repo_root/scripts/run-opportunity-objective-validation.sh"
    ;;
  opportunity_collection)
    run "$repo_root/scripts/check-runtime-stabilization-boundaries.sh"
    run "$repo_root/scripts/run-opportunity-collection-validation.sh"
    ;;
  reconciled_campaign)
    run "$repo_root/scripts/check-runtime-stabilization-boundaries.sh"
    run_reconciled_campaign_slice
    ;;
  desktop)
    run "$repo_root/scripts/check-runtime-stabilization-boundaries.sh"
    run_desktop_slice
    ;;
  local_diagnostic)
    run "$repo_root/scripts/check-runtime-stabilization-boundaries.sh"
    run_local_diagnostic_slice
    ;;
  profiles)
    run "$repo_root/scripts/check-runtime-stabilization-boundaries.sh"
    run_release_profiles
    ;;
  all)
    run "$repo_root/scripts/check-runtime-stabilization-boundaries.sh"
    run_parser_slice
    run_projection_slice
    run_entry_slice
    run_persistence_slice
    run_parent_economics_slice
    run_entry_eligibility_slice
    run "$repo_root/scripts/run-opportunity-objective-validation.sh"
    run "$repo_root/scripts/run-opportunity-collection-validation.sh"
    run_reconciled_campaign_slice
    run_desktop_slice
    run_local_diagnostic_slice
    run_release_profiles
    ;;
  *)
    echo "Usage: $0 [boundaries|parser|projection|entry|persistence|parent_economics|entry_eligibility|opportunity_objective|opportunity_collection|reconciled_campaign|desktop|local_diagnostic|profiles|all]" >&2
    exit 1
    ;;
esac
