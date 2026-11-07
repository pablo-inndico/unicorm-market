CREATE TABLE IF NOT EXISTS policy_comparisons (
    comparison_id TEXT PRIMARY KEY,
    decision_id TEXT NOT NULL,
    evaluated_at_ms INTEGER NOT NULL,
    soft_timeout_metrics_json TEXT NOT NULL,
    fixed_timeout_metrics_json TEXT NOT NULL,
    rollback_reference INTEGER NOT NULL,
    acceptance_passed INTEGER NOT NULL,
    FOREIGN KEY (decision_id) REFERENCES decisions(decision_id)
);
