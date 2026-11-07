CREATE TABLE IF NOT EXISTS position_reviews (
    review_id TEXT PRIMARY KEY,
    shadow_trade_id TEXT NOT NULL,
    decision_id TEXT NOT NULL,
    evaluated_at_ms INTEGER NOT NULL,
    trigger TEXT NOT NULL,
    disposition TEXT NOT NULL,
    exit_utility_bps REAL NOT NULL,
    hold_utility_bps REAL NOT NULL,
    action_utility_bps REAL NOT NULL,
    requested_fraction REAL NOT NULL,
    executable_fraction REAL NOT NULL,
    uncertainty_bps REAL NOT NULL,
    regularization_penalty_bps REAL NOT NULL,
    safety_override INTEGER NOT NULL,
    hard_safety_expiry_at_ms INTEGER NOT NULL,
    next_review_at_ms INTEGER,
    explanation TEXT NOT NULL,
    FOREIGN KEY (shadow_trade_id) REFERENCES shadow_trades(shadow_trade_id),
    FOREIGN KEY (decision_id) REFERENCES decisions(decision_id)
);

CREATE TABLE IF NOT EXISTS entry_timing_evaluations (
    evaluation_id TEXT PRIMARY KEY,
    decision_id TEXT NOT NULL,
    evaluated_at_ms INTEGER NOT NULL,
    direction TEXT NOT NULL,
    selected_action TEXT,
    selected_alpha REAL,
    alternatives_json TEXT NOT NULL,
    explanation TEXT NOT NULL,
    FOREIGN KEY (decision_id) REFERENCES decisions(decision_id)
);

CREATE TABLE IF NOT EXISTS decision_latency (
    latency_id TEXT PRIMARY KEY,
    decision_id TEXT NOT NULL,
    canonical_revision INTEGER NOT NULL,
    event_at_ms INTEGER,
    horizon_ready_at_ms INTEGER,
    calculation_completed_at_ms INTEGER NOT NULL,
    publication_at_ms INTEGER,
    canonical_to_horizon_ms INTEGER,
    horizon_to_risk_ms INTEGER,
    risk_to_decision_ms INTEGER,
    decision_to_persistence_enqueue_ms INTEGER,
    persistence_to_publication_ms INTEGER,
    FOREIGN KEY (decision_id) REFERENCES decisions(decision_id)
);
