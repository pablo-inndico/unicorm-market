PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;
PRAGMA temp_store = MEMORY;
PRAGMA busy_timeout = 5000;

CREATE TABLE IF NOT EXISTS sessions (
    session_id TEXT PRIMARY KEY,
    started_at_ms INTEGER NOT NULL,
    ended_at_ms INTEGER,
    pnl_percent REAL NOT NULL,
    drawdown_from_peak REAL NOT NULL,
    entries_taken INTEGER NOT NULL,
    consecutive_losses INTEGER NOT NULL,
    risk_level TEXT,
    risk_action TEXT,
    risk_explanation TEXT
);

CREATE TABLE IF NOT EXISTS decisions (
    decision_id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL,
    symbol TEXT NOT NULL,
    direction TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL,
    entry_price REAL NOT NULL,
    stop_price REAL NOT NULL,
    quantity REAL NOT NULL,
    belief_direction TEXT NOT NULL,
    belief_strength REAL NOT NULL,
    agreement REAL NOT NULL,
    conflict REAL NOT NULL,
    freshest_observed_at_ms INTEGER NOT NULL,
    expected_horizon_secs INTEGER NOT NULL,
    risk_level TEXT NOT NULL,
    risk_action TEXT NOT NULL,
    risk_explanation TEXT NOT NULL,
    execution_mode TEXT NOT NULL,
    decision_kind TEXT NOT NULL,
    note TEXT,
    FOREIGN KEY (session_id) REFERENCES sessions(session_id)
);

CREATE TABLE IF NOT EXISTS risk_snapshots (
    risk_snapshot_id TEXT PRIMARY KEY,
    decision_id TEXT NOT NULL,
    observed_at_ms INTEGER NOT NULL,
    level TEXT NOT NULL,
    action TEXT NOT NULL,
    explanation TEXT NOT NULL,
    FOREIGN KEY (decision_id) REFERENCES decisions(decision_id)
);

CREATE TABLE IF NOT EXISTS shadow_trades (
    shadow_trade_id TEXT PRIMARY KEY,
    decision_id TEXT NOT NULL,
    symbol TEXT NOT NULL,
    direction TEXT NOT NULL,
    entered_at_ms INTEGER NOT NULL,
    expires_at_ms INTEGER NOT NULL,
    entry_price REAL NOT NULL,
    target_price REAL NOT NULL,
    stop_price REAL NOT NULL,
    quantity REAL NOT NULL,
    fee_bps REAL NOT NULL,
    slippage_bps REAL NOT NULL,
    status TEXT NOT NULL,
    exit_price REAL,
    exit_reason TEXT,
    FOREIGN KEY (decision_id) REFERENCES decisions(decision_id)
);

CREATE TABLE IF NOT EXISTS feature_snapshots (
    feature_snapshot_id TEXT PRIMARY KEY,
    symbol TEXT NOT NULL,
    version TEXT NOT NULL,
    observed_at_ms INTEGER NOT NULL,
    observation_count INTEGER NOT NULL,
    active_feature_slugs TEXT NOT NULL,
    evidence_count INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS feature_evidence (
    feature_snapshot_id TEXT NOT NULL,
    evidence_index INTEGER NOT NULL,
    source TEXT NOT NULL,
    direction TEXT NOT NULL,
    strength REAL NOT NULL,
    reliability REAL NOT NULL,
    observed_at_ms INTEGER NOT NULL,
    PRIMARY KEY (feature_snapshot_id, evidence_index),
    FOREIGN KEY (feature_snapshot_id) REFERENCES feature_snapshots(feature_snapshot_id)
);

CREATE TABLE IF NOT EXISTS model_manifests (
    manifest_key TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    version TEXT NOT NULL,
    feature_snapshot_version TEXT NOT NULL,
    hypothesis TEXT NOT NULL,
    rationale TEXT NOT NULL,
    validation_methodology TEXT NOT NULL,
    validation_window_start_ms INTEGER NOT NULL,
    validation_window_end_ms INTEGER NOT NULL,
    created_at_ms INTEGER NOT NULL,
    artifact_id TEXT,
    artifact_uri TEXT,
    artifact_checksum TEXT
);

CREATE TABLE IF NOT EXISTS model_registry (
    registry_key TEXT PRIMARY KEY,
    manifest_key TEXT NOT NULL,
    stage TEXT NOT NULL,
    registered_at_ms INTEGER NOT NULL,
    predecessor_kind TEXT,
    FOREIGN KEY (manifest_key) REFERENCES model_manifests(manifest_key)
);

CREATE INDEX IF NOT EXISTS idx_feature_snapshots_symbol_time
    ON feature_snapshots(symbol, observed_at_ms);

CREATE INDEX IF NOT EXISTS idx_feature_evidence_snapshot_index
    ON feature_evidence(feature_snapshot_id, evidence_index);

CREATE INDEX IF NOT EXISTS idx_risk_snapshots_decision_time
    ON risk_snapshots(decision_id, observed_at_ms);

CREATE INDEX IF NOT EXISTS idx_decisions_session_time
    ON decisions(session_id, created_at_ms);

CREATE INDEX IF NOT EXISTS idx_shadow_trades_symbol_time
    ON shadow_trades(symbol, entered_at_ms);

CREATE INDEX IF NOT EXISTS idx_model_registry_stage_time
    ON model_registry(stage, registered_at_ms);
