#!/usr/bin/env bash

set -euo pipefail
repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
allow_cross_family_reason=""
declare -a input_paths=()
declare -a families=()
declare -a unknowns=()
while (($# > 0)); do
  case "$1" in
    --allow-cross-family)
      shift
      if (($# == 0)); then
        echo "Missing reason for --allow-cross-family" >&2
        exit 1
      fi
      allow_cross_family_reason="$1"
      ;;
    *)
      input_paths+=("$1")
      ;;
  esac
  shift
done
if ((${#input_paths[@]} == 0)); then
  echo "Usage: $0 [--allow-cross-family \"reason\"] <changed-path>..." >&2
  exit 1
fi

family_exists() {
  local value="$1"
  local existing
  for existing in "${families[@]:-}"; do
    if [[ "$existing" == "$value" ]]; then
      return 0
    fi
  done
  return 1
}
classify_family() {
  local relative_path="$1"

  case "$relative_path" in
    versions/v1/crates/domain/src/timing_confirmation.rs|\
    versions/v1/crates/domain/src/timing_confirmation_tests.rs|\
    versions/v1/crates/market-state/src/confirmation_context.rs|\
    versions/v1/crates/market-state/src/confirmation_context_tests.rs|\
    versions/v1/crates/market-state/src/lib.rs|\
    versions/v1/crates/risk/src/timing_confirmation.rs|\
    versions/v1/crates/risk/src/timing_confirmation/*|\
    versions/v1/crates/risk/src/timing_confirmation_tests.rs|\
    versions/v1/crates/simulation/src/lib.rs|\
    versions/v1/crates/simulation/src/validation.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/timing_confirmation.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/timing_confirmation/*|\
    versions/v1/crates/realtime-runtime/src/runtime/tests/timing_confirmation.rs|\
    versions/v1/crates/sqlite-adapter/src/confirmation_audit_tests.rs|\
    versions/v1/crates/sqlite-adapter/src/operational_confirmation.rs|\
    versions/v1/crates/sqlite-adapter/src/records/timing_confirmation.rs|\
    versions/v1/crates/sqlite-adapter/src/timing_confirmation_validation.rs|\
    migrations/sqlite/0011_timing_confirmation_audit.sql)
      echo "thesis_timing_confirmation"
      ;;
    versions/v1/crates/realtime-runtime/src/payload.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/ingest.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/external_work.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/depth_recovery.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/depth_recovery/bridge.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/tests/parse_candidate.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/tests/parse_corpus.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/tests/depth_recovery.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/tests/depth_recovery/support.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/tests/external_workers.rs)
      echo "parser"
      ;;
    versions/v1/crates/realtime-runtime/src/runtime/projection.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/projection/*|\
    versions/v1/crates/realtime-runtime/src/runtime/runner.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/runner/*|\
    versions/v1/crates/realtime-runtime/src/runtime/support.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/microstructure.rs|\
    versions/v1/crates/realtime-runtime/src/view.rs|\
    versions/v1/crates/realtime-runtime/src/view/*|\
    versions/v1/crates/realtime-runtime/src/live_diagnostic.rs|\
    versions/v1/crates/realtime-runtime/src/live_diagnostic/*|\
    versions/v1/crates/realtime-runtime/src/runtime/tests/canonical_replay.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/tests/runner.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/tests/runner/*|\
    versions/v1/crates/realtime-runtime/src/runtime/tests/runtime_update_fixture.rs)
      echo "projection"
      ;;
    versions/v1/crates/domain/src/parent_economics_diagnostic.rs|\
    versions/v1/crates/domain/src/parent_economics_diagnostic/*|\
    versions/v1/crates/domain/src/parent_economics_diagnostic_tests.rs|\
    versions/v1/crates/domain/src/barrier.rs|\
    versions/v1/crates/domain/src/parent_plan_reconciliation.rs|\
    versions/v1/crates/intelligence/src/barrier_forecast.rs|\
    versions/v1/crates/intelligence/src/engine.rs|\
    versions/v1/crates/intelligence/src/engine_test_support.rs|\
    versions/v1/crates/intelligence/src/engine_tests.rs|\
    versions/v1/crates/intelligence/src/lib.rs|\
    versions/v1/crates/risk/src/dynamic_barrier.rs|\
    versions/v1/crates/risk/src/dynamic_barrier/*|\
    versions/v1/crates/risk/src/dynamic_barrier_tests.rs|\
    versions/v1/crates/risk/src/parent_plan_reconciliation.rs|\
    versions/v1/crates/risk/src/parent_plan_reconciliation_tests.rs|\
    versions/v1/crates/realtime-runtime/src/parent_plan_configuration.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/forecast_composition.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/trading/*|\
    versions/v1/crates/sqlite-adapter/src/migration_parent_economics.rs|\
    versions/v1/crates/sqlite-adapter/src/parent_economics*.rs|\
    versions/v1/crates/sqlite-adapter/src/parent_plan_reconciliation_codec.rs|\
    versions/v1/crates/sqlite-adapter/examples/parent-economics-diagnostic.rs|\
    migrations/sqlite/0017_parent_plan_economics_diagnostic.sql)
      echo "parent_plan_economics_diagnostic"
      ;;
    versions/v1/crates/domain/src/entry_eligibility_diagnostic.rs|\
    versions/v1/crates/domain/src/entry_eligibility_diagnostic/*|\
    versions/v1/crates/domain/src/entry_eligibility_diagnostic_tests.rs|\
    versions/v1/crates/domain/src/entry_eligibility_diagnostic_test_support.rs|\
    versions/v1/crates/sqlite-adapter/src/entry_eligibility*.rs|\
    versions/v1/crates/sqlite-adapter/src/migration_entry_eligibility.rs|\
    versions/v1/crates/realtime-runtime/src/entry_eligibility_local*.rs)
      echo "entry_eligibility_diagnostic"
      ;;
    versions/v1/crates/domain/src/phase3_opportunity_objective.rs|versions/v1/crates/domain/src/phase3_opportunity_objective/*|\
    versions/v1/crates/domain/src/phase3_opportunity_objective_tests.rs|versions/v1/crates/realtime-runtime/src/opportunity_objective_local.rs|\
    versions/v1/crates/realtime-runtime/src/opportunity_objective_local/*|versions/v1/crates/realtime-runtime/src/opportunity_objective_local_tests.rs)
      echo "phase3_opportunity_objective"
      ;;
    versions/v1/crates/domain/src/phase3_opportunity_collection.rs|versions/v1/crates/domain/src/phase3_opportunity_collection/*|\
    versions/v1/crates/domain/src/phase3_opportunity_collection_tests.rs|\
    versions/v1/crates/sqlite-adapter/src/opportunity_collection_source.rs|\
    versions/v1/crates/sqlite-adapter/src/opportunity_collection_source/*|\
    versions/v1/crates/sqlite-adapter/src/opportunity_collection_source_tests.rs|\
    versions/v1/crates/realtime-runtime/src/opportunity_collection_local.rs|\
    versions/v1/crates/realtime-runtime/src/opportunity_collection_local/*|\
    versions/v1/crates/realtime-runtime/src/opportunity_collection_local_tests.rs|\
    versions/v1/crates/realtime-runtime/src/opportunity_collection_orchestration.rs|\
    versions/v1/crates/realtime-runtime/src/opportunity_collection_orchestration/*|\
    versions/v1/crates/realtime-runtime/src/opportunity_collection_orchestration_tests.rs)
      echo "phase3_opportunity_collection"
      ;;
    versions/v1/crates/domain/src/pretrade_risk.rs|\
    versions/v1/crates/risk/src/context.rs|\
    versions/v1/crates/risk/src/position_sizing_rule.rs|\
    versions/v1/crates/risk/src/trade_risk_tests.rs)
      echo "quote_funded_risk"
      ;;
    versions/v1/crates/risk/src/entry_timing.rs|\
    versions/v1/crates/risk/src/entry_timing/*|\
    versions/v1/crates/risk/src/entry_timing/**/*)
      echo "entry_search"
      ;;
    versions/v1/crates/sqlite-adapter/src/staged_entry_validation.rs|\
    versions/v1/crates/sqlite-adapter/src/shadow_evidence*.rs|\
    versions/v1/crates/sqlite-adapter/src/audit_sink.rs|\
    versions/v1/crates/sqlite-adapter/src/account_health_audit.rs|\
    versions/v1/crates/sqlite-adapter/src/account_health_replay.rs|\
    versions/v1/crates/sqlite-adapter/src/account_health_replay_codec.rs|\
    versions/v1/crates/sqlite-adapter/src/account_health_replay_tests.rs|\
    versions/v1/crates/sqlite-adapter/src/records/mod.rs|\
    versions/v1/crates/sqlite-adapter/src/records/account_health.rs|\
    versions/v1/crates/sqlite-adapter/src/records/outcome.rs|\
    versions/v1/crates/sqlite-adapter/src/records/shadow.rs|\
    versions/v1/crates/sqlite-adapter/src/records/shadow_evidence.rs|\
    versions/v1/crates/sqlite-adapter/src/records/timing.rs|\
    versions/v1/crates/sqlite-adapter/src/records/execution_assessment.rs|\
    versions/v1/crates/sqlite-adapter/src/operational.rs|\
    versions/v1/crates/sqlite-adapter/src/operational_execution.rs|\
    versions/v1/crates/sqlite-adapter/src/operational_support.rs|\
    versions/v1/crates/sqlite-adapter/src/migrations.rs|\
    versions/v1/crates/sqlite-adapter/src/forward_replay.rs|\
    versions/v1/crates/sqlite-adapter/src/forward_replay_boundaries.rs|\
    versions/v1/crates/sqlite-adapter/src/forward_replay_queries.rs|\
    versions/v1/crates/sqlite-adapter/src/forward_replay_diagnostics.rs|\
    versions/v1/crates/sqlite-adapter/src/forward_replay_tests.rs|\
    versions/v1/crates/sqlite-adapter/src/rollout_gate.rs|\
    versions/v1/crates/sqlite-adapter/src/runtime_rollout_calibration.rs|\
    versions/v1/crates/sqlite-adapter/src/runtime_rollout_fill_calibration.rs|\
    versions/v1/crates/sqlite-adapter/src/runtime_rollout_forecast_rows.rs|\
    versions/v1/crates/sqlite-adapter/src/runtime_rollout_forecast_calibration.rs|\
    versions/v1/crates/sqlite-adapter/src/runtime_rollout_calibration_rows.rs|\
    versions/v1/crates/sqlite-adapter/src/runtime_rollout_calibration_tests.rs|\
    versions/v1/crates/sqlite-adapter/src/runtime_rollout_sensitivity.rs|\
    versions/v1/crates/sqlite-adapter/src/runtime_rollout_validation.rs|\
    versions/v1/crates/sqlite-adapter/src/runtime_rollout_validation_tests.rs|\
    versions/v1/crates/sqlite-adapter/src/schema_introspection.rs|\
    versions/v1/crates/sqlite-adapter/src/entry_timing_research/mod.rs|\
    versions/v1/crates/sqlite-adapter/src/entry_timing_research/tests.rs|\
    versions/v1/crates/sqlite-adapter/src/entry_timing_research/types/mod.rs|\
    versions/v1/crates/sqlite-adapter/src/entry_timing_research/types/slice.rs|\
    versions/v1/crates/sqlite-adapter/src/entry_timing_research/types/reports.rs|\
    versions/v1/crates/sqlite-adapter/src/entry_timing_research/parser/mod.rs|\
    versions/v1/crates/sqlite-adapter/src/entry_timing_research/parser/helpers.rs|\
    versions/v1/crates/sqlite-adapter/src/entry_timing_research/baseline/mod.rs|\
    versions/v1/crates/sqlite-adapter/src/entry_timing_research/baseline/shared.rs|\
    versions/v1/crates/sqlite-adapter/src/entry_timing_research/baseline/dataset.rs|\
    versions/v1/crates/sqlite-adapter/src/entry_timing_research/baseline/lift.rs|\
    versions/v1/crates/sqlite-adapter/src/entry_timing_research/baseline/models.rs|\
    versions/v1/crates/sqlite-adapter/src/entry_timing_research/baseline/models/probability.rs|\
    versions/v1/crates/sqlite-adapter/src/entry_timing_research/baseline/models/value.rs|\
    versions/v1/crates/sqlite-adapter/src/operational_tests.rs|\
    versions/v1/crates/sqlite-adapter/src/operational_assessment_tests.rs|\
    versions/v1/crates/sqlite-adapter/src/migrations_tests.rs|\
    versions/v1/crates/sqlite-adapter/examples/latest-forward-replay.rs|\
    versions/v1/crates/sqlite-adapter/examples/runtime-rollout-validation.rs|\
    versions/v1/crates/sqlite-adapter/examples/shadow-evidence-baseline.rs|\
    versions/v1/crates/sqlite-adapter/examples/entry-timing-research.rs|\
    versions/v1/crates/sqlite-adapter/src/lib.rs|\
    versions/v1/crates/sqlite-adapter/src/repositories.rs|\
    versions/v1/crates/domain/src/continuity.rs|\
    versions/v1/crates/domain/src/edge.rs|\
    versions/v1/crates/domain/src/entry_timing.rs|\
    versions/v1/crates/domain/src/footprint.rs|\
    versions/v1/crates/domain/src/position_review.rs|\
    versions/v1/crates/domain/src/shadow_evidence.rs|\
    versions/v1/crates/domain/src/shadow_evidence/*.rs|\
    versions/v1/crates/domain/src/shadow_evidence_tests.rs|\
    versions/v1/crates/domain/src/test_fixtures.rs|\
    versions/v1/crates/execution/src/eligibility.rs|\
    versions/v1/crates/realtime-runtime/src/audit.rs|\
    versions/v1/crates/realtime-runtime/src/audit_outbox.rs|\
    versions/v1/crates/realtime-runtime/src/audit_outbox_tests.rs|\
    versions/v1/crates/realtime-runtime/src/audit_shutdown.rs|\
    versions/v1/crates/realtime-runtime/src/account_health_audit.rs|\
    versions/v1/crates/realtime-runtime/src/account_health_audit_tests.rs|\
    versions/v1/crates/realtime-runtime/src/session_health.rs|\
    versions/v1/crates/realtime-runtime/src/session_health_tests.rs|\
    versions/v1/crates/realtime-runtime/examples/bounded-shadow-session.rs|\
    versions/v1/crates/realtime-runtime/src/lib.rs|\
    versions/v1/crates/realtime-runtime/src/runtime.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/state.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/audit_helpers.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/economic_semantics.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/risk.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/trade_management.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/trading.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/tests/belief.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/tests/economic_contracts.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/tests/account_margin_lifecycle.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/tests/payload.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/tests/parent_plan_replay.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/tests/mod.rs|\
    migrations/sqlite/0009_entry_timing_impact_summary.sql|\
    migrations/sqlite/0010_impact_audit_persistence.sql|\
    migrations/sqlite/0012_shadow_evidence_baseline.sql|\
    migrations/sqlite/0013_shadow_session_configuration.sql|\
    migrations/sqlite/0016_shadow_reporting_decision_link_indexes.sql)
      echo "persistence_analytics"
      ;;
    versions/v1/crates/domain/src/shadow_campaign.rs|\
    versions/v1/crates/domain/src/shadow_campaign/*|\
    versions/v1/crates/domain/src/shadow_campaign_tests.rs|\
    versions/v1/crates/domain/src/reconciled_campaign_evidence*.rs|\
    versions/v1/crates/domain/src/reconciled_campaign_evidence/*|\
    versions/v1/crates/sqlite-adapter/src/shadow_campaign*.rs|\
    versions/v1/crates/sqlite-adapter/src/reconciled_campaign*.rs|\
    versions/v1/crates/realtime-runtime/src/bounded_session.rs|\
    versions/v1/crates/realtime-runtime/src/shadow_campaign*.rs|\
    versions/v1/crates/realtime-runtime/src/reconciled_campaign*.rs|\
    versions/v1/crates/realtime-runtime/src/shadow_campaign_local/*|\
    versions/v1/crates/realtime-runtime/examples/phase3-shadow-campaign.rs|\
    migrations/sqlite/0015_shadow_campaign_state.sql)
      echo "external_shadow_campaign"
      ;;
    apps/desktop/src/data/live-view.ts|\
    apps/desktop/src/data/live-view-contract.ts|\
    apps/desktop/src/data/live-view-helpers.ts|\
    apps/desktop/src/data/live-view-settings.ts|\
    apps/desktop/src/data/initial-live-view.ts|\
    apps/desktop/src/data/campaign-status.ts|\
    apps/desktop/src/data/account-health.ts|\
    apps/desktop/src/data/runtime-surface.ts|\
    apps/desktop/src/data/entry-timing.ts|\
    apps/desktop/src/data/entry-timing-forecast.ts|\
    apps/desktop/src/data/entry-timing-contract.ts|\
    apps/desktop/src/data/parent-plan.ts|\
    apps/desktop/src/data/shadow-evidence.ts|\
    apps/desktop/src/data/shadow-evidence.test.ts|\
    apps/desktop/src/contracts/backend-view.ts|\
    apps/desktop/src/contracts/trade-view.ts|\
    apps/desktop/src/contracts/backend-view.economic.test.ts|\
    apps/desktop/src/contracts/backend-view.test.ts|\
    apps/desktop/src/data/entry-timing.test.ts|\
    apps/desktop/src/data/entry-card-state.ts|\
    apps/desktop/src/data/entry-card-state.test.ts|\
    apps/desktop/src/lib/workspace-summary.test.ts|\
    apps/desktop/src/components/AppShell.tsx|\
    apps/desktop/src/App.tsx|\
    apps/desktop/src/components/shadow-evidence-layout.test.ts|\
    apps/desktop/src/components/app-shell-layout.test.ts|\
    apps/desktop/src/components/AccountHealthPanel.tsx|\
    apps/desktop/src/components/account-health-presenter.ts|\
    apps/desktop/src/components/account-health-presenter.test.ts|\
    apps/desktop/src/components/TradeDetailPanel.tsx|\
    apps/desktop/src/components/EntryTimingPanel.tsx|\
    apps/desktop/src/components/entry-timing/presenter.tsx|\
    apps/desktop/src/components/ConnectionStrip.tsx|\
    apps/desktop/src/components/RuntimeLatencyPanel.tsx|\
    apps/desktop/src/components/EconomicCompatibilityPanel.tsx|\
    apps/desktop/src/pages/OperatePage.tsx|\
    apps/desktop/src/pages/EvidencePage.tsx|\
    apps/desktop/src-tauri/src/lib.rs|\
    apps/desktop/src-tauri/src/lib_tests.rs|\
    apps/desktop/src-tauri/src/campaign_status.rs|\
    apps/desktop/src-tauri/src/live_diagnostic.rs|\
    apps/desktop/src-tauri/src/shadow_evidence.rs|\
    apps/desktop/src-tauri/src/shadow_evidence_tests.rs)
      echo "desktop_mapping"
      ;;
    versions/v1/crates/domain/src/lib.rs|\
    versions/v1/crates/domain/src/margin.rs|\
    versions/v1/crates/domain/src/margin_evidence.rs|\
    versions/v1/crates/domain/src/margin_health.rs|\
    versions/v1/crates/domain/src/margin_profile.rs|\
    versions/v1/crates/domain/src/margin_tests.rs|\
    versions/v1/crates/domain/src/horizon.rs|\
    versions/v1/crates/domain/src/pretrade_risk.rs|\
    versions/v1/crates/risk/src/account_margin.rs|\
    versions/v1/crates/risk/src/account_margin_liquidation.rs|\
    versions/v1/crates/risk/src/account_margin_scenarios.rs|\
    versions/v1/crates/risk/src/account_health.rs|\
    versions/v1/crates/risk/src/account_margin_rule.rs|\
    versions/v1/crates/risk/src/account_margin_tests.rs|\
    versions/v1/crates/risk/src/account_margin_replay_tests.rs|\
    versions/v1/crates/risk/src/entry_plan.rs|\
    versions/v1/crates/risk/src/schedule_margin.rs|\
    versions/v1/crates/risk/src/lib.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/account_state.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/ingest.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/state.rs|\
    versions/v1/crates/sqlite-adapter/src/margin_profile.rs|\
    versions/v1/crates/sqlite-adapter/src/margin_profile_scenarios.rs|\
    versions/v1/crates/sqlite-adapter/src/margin_profile_tests.rs|\
    versions/v1/crates/sqlite-adapter/src/migrations.rs|\
    versions/v1/crates/realtime-runtime/src/control.rs|\
    versions/v1/crates/realtime-runtime/src/runtime/trading.rs|\
    apps/desktop/src-tauri/src/lib.rs|\
    apps/desktop/src/data/shadow-margin-profile.ts|\
    apps/desktop/src/data/shadow-margin-profile.test.ts|\
    apps/desktop/src/components/ShadowMarginProfilePanel.tsx|\
    apps/desktop/src/pages/SettingsPage.tsx)
      echo "account_margin_safety"
      ;;
    versions/v1/crates/operator-live-diagnostics/src/*|\
    versions/v1/crates/operator-live-diagnostics-mcp/src/*)
      echo "local_diagnostic_adapter"
      ;;
    versions/v2/crates/market-data-binance/src/*)
      echo "v2_market_ingestion"
      ;;
    versions/v2/crates/runtime-core/src/canonical_book*.rs|\
    versions/v2/crates/runtime-core/src/exact_grid.rs|\
    versions/v2/crates/runtime-core/src/market.rs|\
    versions/v2/crates/runtime-core/src/market_*.rs|\
    versions/v2/crates/runtime-core/src/context.rs|\
    versions/v2/crates/runtime-core/src/context_*.rs|\
    versions/v2/crates/runtime-core/src/horizon.rs|\
    versions/v2/crates/runtime-core/src/runtime_clock.rs|\
    versions/v2/crates/runtime-core/src/runtime_spec.rs|\
    versions/v2/crates/runtime-core/src/session_runtime.rs|\
    versions/v2/crates/runtime-core/src/session_runtime_*.rs)
      echo "v2_canonical_market_truth"
      ;;
    versions/v2/crates/runtime-core/src/evidence_*.rs)
      echo "v2_evidence_authority"
      ;;
    versions/v2/Cargo.lock|\
    versions/v2/crates/runtime-core/src/settings.rs|\
    versions/v2/crates/runtime-core/src/settings/*|\
    versions/v2/crates/runtime-core/src/measurement.rs|\
    versions/v2/crates/runtime-core/src/measurement_spec.rs|\
    versions/v2/crates/runtime-core/src/lib.rs|\
    versions/v2/crates/market-observation/src/positioning.rs|\
    versions/v2/crates/market-observation/src/positioning_spec.rs|\
    versions/v2/crates/market-observation/src/positioning/top_position.rs|\
    versions/v2/crates/market-observation/src/positioning/top_position/payload_spec.rs|\
    versions/v2/crates/market-observation/src/positioning/top_position/quality_kind.rs|\
    versions/v2/crates/market-observation/src/positioning/top_position/quality.rs|\
    versions/v2/crates/market-observation/src/positioning/top_position/snapshot.rs|\
    versions/v2/crates/market-observation/src/positioning/top_position/state.rs|\
    versions/v2/crates/market-observation/src/positioning/top_position/state_snapshot.rs|\
    versions/v2/crates/market-observation/src/positioning/top_position/change_qualification.rs|\
    versions/v2/crates/market-observation/src/positioning/top_position/quality_spec.rs|\
    versions/v2/crates/market-observation/src/positioning/top_position/quality_telemetry_spec.rs|\
    versions/v2/crates/market-observation/src/positioning/top_position/state_spec.rs|\
    versions/v2/crates/market-observation/src/positioning/top_position/state_change_spec.rs|\
    versions/v2/crates/market-observation/src/positioning/top_position/change_qualification_spec.rs|\
    versions/v2/crates/market-observation/src/positioning/top_position/access_spec.rs|\
    versions/v2/crates/market-observation/src/positioning/top_position/change.rs|\
    versions/v2/crates/market-observation/src/positioning/top_position/change_spec.rs|\
    versions/v2/crates/market-observation/src/positioning/top_position/adversarial_spec.rs|\
    versions/v2/crates/market-observation/src/positioning/top_position/contract_spec.rs|\
    versions/v2/crates/market-observation/src/positioning/top_account.rs|\
    versions/v2/crates/market-observation/src/positioning/top_account/change.rs|\
    versions/v2/crates/market-observation/src/positioning/top_account/change_spec.rs|\
    versions/v2/crates/market-observation/src/positioning/top_account/adversarial_spec.rs|\
    versions/v2/crates/market-observation/src/positioning/top_account/contract_spec.rs|\
    versions/v2/crates/market-observation/src/positioning/top_account/payload_spec.rs|\
    versions/v2/crates/market-observation/src/positioning/top_account/quality_kind.rs|\
    versions/v2/crates/market-observation/src/positioning/top_account/quality.rs|\
    versions/v2/crates/market-observation/src/positioning/top_account/snapshot.rs|\
    versions/v2/crates/market-observation/src/positioning/top_account/state.rs|\
    versions/v2/crates/market-observation/src/positioning/top_account/state_snapshot.rs|\
    versions/v2/crates/market-observation/src/positioning/top_account/change_qualification.rs|\
    versions/v2/crates/market-observation/src/positioning/top_account/quality_spec.rs|\
    versions/v2/crates/market-observation/src/positioning/top_account/quality_telemetry_spec.rs|\
    versions/v2/crates/market-observation/src/positioning/top_account/state_spec.rs|\
    versions/v2/crates/market-observation/src/positioning/top_account/state_change_spec.rs|\
    versions/v2/crates/market-observation/src/positioning/top_account/change_qualification_spec.rs|\
    versions/v2/crates/market-observation/src/positioning/top_account/access_spec.rs|\
    versions/v2/crates/market-observation/src/positioning/quality.rs|\
    versions/v2/crates/market-observation/src/positioning/quality_spec.rs|\
    versions/v2/crates/market-observation/src/positioning/quality_telemetry_spec.rs|\
    versions/v2/crates/market-observation/src/positioning/state.rs|\
    versions/v2/crates/market-observation/src/positioning/change.rs|\
    versions/v2/crates/market-observation/src/positioning/change_spec.rs|\
    versions/v2/crates/market-observation/src/positioning/change_adversarial_spec.rs|\
    versions/v2/crates/market-observation/src/positioning/change_qualification.rs|\
    versions/v2/crates/market-observation/src/positioning/change_qualification_spec.rs|\
    versions/v2/crates/market-observation/src/positioning/state_change_spec.rs|\
    versions/v2/crates/market-observation/src/positioning/snapshot.rs|\
    versions/v2/crates/market-observation/src/positioning/state_spec.rs|\
    versions/v2/crates/market-observation/src/metric.rs|\
    versions/v2/crates/market-observation/src/observation.rs|\
    versions/v2/crates/market-observation/src/publication_qualification.rs|\
    versions/v2/crates/market-observation/src/publication_qualification_spec.rs|\
    versions/v2/crates/market-observation/src/point_currency.rs|\
    versions/v2/crates/market-observation/src/point_currency_spec.rs|\
    versions/v2/crates/market-observation/src/public_trade.rs|\
    versions/v2/crates/market-observation/src/public_trade_spec.rs|\
    versions/v2/crates/market-observation/src/transport_quality.rs|\
    versions/v2/crates/market-observation/src/transport_quality_spec.rs|\
    versions/v2/crates/market-observation/src/observation_spec.rs)
      echo "v2_shared_contracts"
      ;;
    versions/v2/crates/market-observation/src/liquidation.rs|\
    versions/v2/crates/market-observation/src/liquidation_spec.rs|\
    versions/v2/crates/market-observation/src/snapshot.rs|\
    versions/v2/crates/market-observation/src/liquidation/snapshot.rs|\
    versions/v2/crates/market-observation/src/liquidation/snapshot_spec.rs|\
    versions/v2/crates/market-observation/src/liquidation/formula.rs|\
    versions/v2/crates/market-observation/src/liquidation/formula_spec.rs|\
    versions/v2/crates/market-observation/src/liquidation/reducer.rs|\
    versions/v2/crates/market-observation/src/liquidation/reducer_spec.rs|\
    versions/v2/crates/market-observation/src/liquidation/view.rs|\
    versions/v2/crates/market-observation/src/liquidation/exact_sum.rs|\
    versions/v2/crates/market-observation/src/liquidation/exact_sum_spec.rs)
      echo "v2_liquidation_facts"
      ;;
    versions/v2/crates/runtime-core/src/operator*.rs|\
    versions/v2/crates/runtime-core/src/market_visual*.rs|\
    versions/v2/crates/runtime-core/src/market_views.rs)
      echo "v2_operator_contracts"
      ;;
    versions/v2/crates/runtime-core/examples/*)
      echo "v2_canonical_market_truth"
      ;;
    versions/v2/crates/runtime-service/src/*)
      echo "v2_runtime_orchestration"
      ;;
    versions/v2/crates/market-observation/src/lib.rs|\
    versions/v2/crates/market-observation/src/open_interest.rs|\
    versions/v2/crates/market-observation/src/open_interest/reducer.rs|\
    versions/v2/crates/market-observation/src/open_interest/continuation.rs|\
    versions/v2/crates/market-observation/src/open_interest/continuation/validation.rs|\
    versions/v2/crates/market-observation/src/open_interest/continuation/quality.rs|\
    versions/v2/crates/market-observation/src/open_interest/continuation_spec.rs)
      echo "v2_oi_continuation"
      ;;
    versions/v2/crates/market-observation/src/reference.rs|\
    versions/v2/crates/market-observation/src/reference_state_spec.rs|\
    versions/v2/crates/market-observation/src/reference/fact_batch.rs|\
    versions/v2/crates/market-observation/src/reference/state.rs|\
    versions/v2/crates/market-observation/src/reference/period.rs|\
    versions/v2/crates/market-observation/src/reference/period/checkpoint.rs|\
    versions/v2/crates/market-observation/src/reference/state/continuation.rs|\
    versions/v2/crates/market-observation/src/reference/state/continuation/validation.rs|\
    versions/v2/crates/market-observation/src/reference/state/continuation/facts.rs|\
    versions/v2/crates/market-observation/src/reference/period/continuation.rs|\
    versions/v2/crates/market-observation/src/reference/period/continuation/validation.rs|\
    versions/v2/crates/market-observation/src/reference/period/checkpoint/continuation.rs|\
    versions/v2/crates/market-observation/src/reference/period/checkpoint/continuation/validation.rs|\
    versions/v2/crates/market-observation/src/reference/state/continuation_spec.rs|\
    versions/v2/crates/market-observation/src/reference/state/continuation_validation_spec.rs|\
    versions/v2/crates/market-observation/src/reference/state/continuation_fixture_spec.rs)
      echo "v2_reference_continuation"
      ;;
    versions/v2/crates/market-observation/src/rpi_executed.rs|\
    versions/v2/crates/market-observation/src/rpi_executed/exact_sum.rs|\
    versions/v2/crates/market-observation/src/rpi_executed/exact_sum_spec.rs|\
    versions/v2/crates/market-observation/src/rpi_executed/arithmetic.rs|\
    versions/v2/crates/market-observation/src/rpi_executed/arithmetic_spec.rs|\
    versions/v2/crates/market-observation/src/rpi_executed/arithmetic_profile_spec.rs|\
    versions/v2/crates/market-observation/src/rpi_executed/snapshot.rs|\
    versions/v2/crates/market-observation/src/rpi_executed/continuation_exact_spec.rs|\
    versions/v2/crates/market-observation/src/rpi_executed/backing.rs|\
    versions/v2/crates/market-observation/src/rpi_executed/backing/slot.rs|\
    versions/v2/crates/market-observation/src/rpi_executed/backing/cursor.rs|\
    versions/v2/crates/market-observation/src/rpi_executed/continuation.rs|\
    versions/v2/crates/market-observation/src/rpi_executed/continuation/validation.rs|\
    versions/v2/crates/market-observation/src/rpi_executed/continuation/restore.rs|\
    versions/v2/crates/market-observation/src/rpi_executed/backing_spec.rs|\
    versions/v2/crates/market-observation/src/rpi_executed/backing_protocol_spec.rs|\
    versions/v2/crates/market-observation/src/rpi_executed/continuation_spec.rs|\
    versions/v2/crates/market-observation/src/rpi_executed/continuation_profile_spec.rs|\
    versions/v2/crates/market-observation/src/rpi_continuation_characterization_spec.rs)
      echo "v2_rpi_continuation"
      ;;
    versions/v2/crates/market-dataset/src/*|\
    versions/v2/crates/market-dataset/examples/*)
      echo "v2_dataset_replay"
      ;;
    versions/v2/crates/console/Cargo.toml|\
    versions/v2/crates/console/src/*)
      echo "v2_operator_projection"
      ;;
    versions/v2/theory/top-position-ratio-change.md|\
    versions/v2/theory/top-account-ratio-change.md|\
    versions/v2/adr/*|versions/v2/audits/*|versions/v2/contracts/*|\
    versions/v2/fixtures/*|versions/v2/migration/*|versions/v2/scripts/*|versions/v2/README.md)
      echo "supporting_artifact"
      ;;
    docs/*|openspec/*|scripts/*)
      echo "supporting_artifact"
      ;;
    *)
      echo "unknown"
      ;;
  esac
}
normalize_path() {
  local candidate="$1"
  if [[ "$candidate" == "$repo_root/"* ]]; then
    printf '%s\n' "${candidate#"$repo_root"/}"
  else
    printf '%s\n' "$candidate"
  fi
}

for path in "${input_paths[@]}"; do
  relative_path="$(normalize_path "$path")"
  family="$(classify_family "$relative_path")"
  case "$family" in
    supporting_artifact)
      ;;
    unknown)
      unknowns+=("$relative_path")
      ;;
    *)
      if ! family_exists "$family"; then
        families+=("$family")
      fi
      ;;
  esac
done
if ((${#unknowns[@]} > 0)); then
  echo "Slice contains paths outside the runtime-stabilization touch map:" >&2
  for path in "${unknowns[@]}"; do
    echo "  - $path" >&2
  done
  echo "Update docs/performance/runtime-stabilization-contract.md before treating them as a valid slice." >&2
  exit 1
fi

if ((${#families[@]} == 0)); then
  echo "Slice contains only supporting artifacts; no hotspot family violation found."
  exit 0
fi

if ((${#families[@]} > 1)); then
  if [[ -z "$allow_cross_family_reason" ]]; then
    echo "Slice mixes multiple runtime-stabilization hotspot families:" >&2
    for family in "${families[@]}"; do
      echo "  - $family" >&2
    done
    echo "Provide --allow-cross-family \"contract reason\" only when the shared boundary is explicit." >&2
    exit 1
  fi
  echo "Cross-family slice allowed: $allow_cross_family_reason"
  exit 0
fi

for family in "${families[@]}"; do
  echo "Slice stays within hotspot family: $family"
done

# F3 production composition scope: versions/v2/contracts/manifests/top-position-runtime-source.json.
