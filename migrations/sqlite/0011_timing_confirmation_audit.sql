CREATE TABLE IF NOT EXISTS timing_confirmation_audit (
    audit_id TEXT PRIMARY KEY,
    schema_version INTEGER NOT NULL,
    policy_schema_version INTEGER NOT NULL,
    decision_id TEXT,
    shadow_trade_id TEXT,
    strategic_watch_id TEXT NOT NULL,
    thesis_id TEXT NOT NULL,
    tactical_opportunity_id TEXT NOT NULL,
    parent_plan_id TEXT NOT NULL,
    direction TEXT NOT NULL,
    context_observed_at_ms INTEGER,
    input_state TEXT NOT NULL,
    authority TEXT NOT NULL,
    confirmation_state TEXT NOT NULL,
    context_json TEXT NOT NULL,
    confirmation_criteria_json TEXT NOT NULL,
    selected_policy TEXT NOT NULL,
    diagnostic_best_policy TEXT NOT NULL,
    policy_values_json TEXT NOT NULL,
    tactical_expires_at_ms INTEGER NOT NULL,
    transition_from TEXT,
    transition_to TEXT,
    transition_at_ms INTEGER,
    refreshed_from_opportunity_id TEXT,
    terminal_reason TEXT,
    terminal_at_ms INTEGER,
    capture_complete INTEGER NOT NULL,
    created_at_ms INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_timing_confirmation_watch
    ON timing_confirmation_audit(strategic_watch_id, created_at_ms);
CREATE INDEX IF NOT EXISTS idx_timing_confirmation_tactical
    ON timing_confirmation_audit(tactical_opportunity_id, created_at_ms);
CREATE INDEX IF NOT EXISTS idx_timing_confirmation_decision
    ON timing_confirmation_audit(decision_id, created_at_ms);

CREATE TABLE IF NOT EXISTS timing_policy_outcomes (
    outcome_id TEXT PRIMARY KEY,
    audit_id TEXT NOT NULL,
    slice_key TEXT NOT NULL,
    candidate_input_ref TEXT NOT NULL,
    policy TEXT NOT NULL,
    available INTEGER NOT NULL,
    net_pnl_bps REAL,
    explicit_costs_bps REAL,
    mae_bps REAL,
    mfe_bps REAL,
    holding_time_ms INTEGER,
    confirmation_delay_ms INTEGER,
    tactical_refresh_delay_ms INTEGER,
    missed_opportunity_bps REAL,
    fill_quality_bps REAL,
    terminal_reason TEXT,
    unavailable_reason TEXT
);

CREATE INDEX IF NOT EXISTS idx_timing_policy_outcomes_audit
    ON timing_policy_outcomes(audit_id);
CREATE INDEX IF NOT EXISTS idx_timing_policy_outcomes_slice
    ON timing_policy_outcomes(slice_key, policy);
