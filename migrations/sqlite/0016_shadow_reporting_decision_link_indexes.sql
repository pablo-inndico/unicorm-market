CREATE INDEX IF NOT EXISTS idx_decisions_session_time
    ON decisions(session_id, created_at_ms);

CREATE INDEX IF NOT EXISTS idx_risk_snapshots_decision_time
    ON risk_snapshots(decision_id, observed_at_ms);

CREATE INDEX IF NOT EXISTS idx_entry_timing_evaluations_decision_time
    ON entry_timing_evaluations(decision_id, evaluated_at_ms);

CREATE INDEX IF NOT EXISTS idx_shadow_trades_decision_time
    ON shadow_trades(decision_id, entered_at_ms);

CREATE INDEX IF NOT EXISTS idx_decision_latency_decision_time
    ON decision_latency(decision_id, calculation_completed_at_ms);
