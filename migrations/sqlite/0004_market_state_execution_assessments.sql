CREATE TABLE IF NOT EXISTS market_state_assessments (
    market_state_assessment_id TEXT PRIMARY KEY,
    decision_id TEXT NOT NULL,
    feature_snapshot_id TEXT,
    observed_at_ms INTEGER NOT NULL,
    state TEXT NOT NULL,
    directional_bias TEXT NOT NULL,
    strength REAL NOT NULL,
    forced_flow TEXT,
    previous_state TEXT,
    transitioned_at_ms INTEGER,
    time_in_previous_ms INTEGER,
    transition_reason TEXT,
    explanation TEXT NOT NULL,
    provenance_key TEXT,
    retention_policy TEXT,
    FOREIGN KEY (decision_id) REFERENCES decisions(decision_id),
    FOREIGN KEY (feature_snapshot_id) REFERENCES feature_snapshots(feature_snapshot_id)
);

CREATE INDEX IF NOT EXISTS idx_market_state_assessments_decision_time
    ON market_state_assessments(decision_id, observed_at_ms);

CREATE INDEX IF NOT EXISTS idx_market_state_assessments_feature_snapshot
    ON market_state_assessments(feature_snapshot_id);

CREATE TABLE IF NOT EXISTS execution_assessments (
    execution_assessment_id TEXT PRIMARY KEY,
    decision_id TEXT NOT NULL,
    market_state_assessment_id TEXT,
    observed_at_ms INTEGER NOT NULL,
    eligibility TEXT NOT NULL,
    rejection_reason TEXT,
    signal_observed_at_ms INTEGER NOT NULL,
    evaluated_at_ms INTEGER NOT NULL,
    age_ms INTEGER NOT NULL,
    price_distance_bps REAL NOT NULL,
    remaining_edge_bps REAL NOT NULL,
    gross_edge_bps REAL NOT NULL,
    fee_bps REAL NOT NULL,
    spread_bps REAL NOT NULL,
    slippage_bps REAL NOT NULL,
    risk_penalty_bps REAL NOT NULL,
    net_edge_bps REAL NOT NULL,
    explanation TEXT NOT NULL,
    provenance_key TEXT,
    retention_policy TEXT,
    FOREIGN KEY (decision_id) REFERENCES decisions(decision_id),
    FOREIGN KEY (market_state_assessment_id) REFERENCES market_state_assessments(market_state_assessment_id)
);

CREATE INDEX IF NOT EXISTS idx_execution_assessments_decision_time
    ON execution_assessments(decision_id, observed_at_ms);

CREATE INDEX IF NOT EXISTS idx_execution_assessments_market_state
    ON execution_assessments(market_state_assessment_id);
