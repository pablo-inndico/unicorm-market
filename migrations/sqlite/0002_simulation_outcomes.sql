CREATE TABLE IF NOT EXISTS simulation_outcomes (
    simulation_outcome_id TEXT PRIMARY KEY,
    shadow_trade_id TEXT NOT NULL,
    decision_id TEXT NOT NULL,
    feature_snapshot_id TEXT,
    exit_reason TEXT NOT NULL,
    exit_at_ms INTEGER NOT NULL,
    effective_entry_price REAL NOT NULL,
    effective_exit_price REAL NOT NULL,
    gross_pnl_percent REAL NOT NULL,
    net_pnl_percent REAL NOT NULL,
    gross_pnl_quote REAL NOT NULL,
    net_pnl_quote REAL NOT NULL,
    holding_time_ms INTEGER NOT NULL,
    mfe_percent REAL NOT NULL,
    mae_percent REAL NOT NULL,
    FOREIGN KEY (shadow_trade_id) REFERENCES shadow_trades(shadow_trade_id),
    FOREIGN KEY (decision_id) REFERENCES decisions(decision_id),
    FOREIGN KEY (feature_snapshot_id) REFERENCES feature_snapshots(feature_snapshot_id)
);

CREATE INDEX IF NOT EXISTS idx_simulation_outcomes_decision_exit
    ON simulation_outcomes(decision_id, exit_at_ms);

CREATE INDEX IF NOT EXISTS idx_simulation_outcomes_feature_snapshot
    ON simulation_outcomes(feature_snapshot_id);
