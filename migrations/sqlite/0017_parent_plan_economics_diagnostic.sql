ALTER TABLE decisions ADD COLUMN parent_plan_reconciliation_json TEXT;

CREATE TABLE IF NOT EXISTS parent_economics_diagnostic_manifests (
    diagnostic_id TEXT PRIMARY KEY,
    campaign_id TEXT NOT NULL,
    campaign_verdict_id TEXT NOT NULL,
    manifest_fingerprint TEXT NOT NULL,
    configuration_fingerprint TEXT NOT NULL,
    manifest_json TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL,
    simulation_only INTEGER NOT NULL CHECK (simulation_only = 1)
);

CREATE TABLE IF NOT EXISTS parent_economics_diagnostic_sources (
    diagnostic_id TEXT NOT NULL,
    sequence INTEGER NOT NULL,
    attempt_id TEXT NOT NULL,
    symbol TEXT NOT NULL,
    report_id TEXT NOT NULL,
    report_fingerprint TEXT NOT NULL,
    configuration_fingerprint TEXT NOT NULL,
    session_id TEXT NOT NULL,
    window_start_ms INTEGER NOT NULL,
    window_end_ms INTEGER NOT NULL,
    final_canonical_revision INTEGER NOT NULL,
    PRIMARY KEY (diagnostic_id, sequence),
    UNIQUE (diagnostic_id, attempt_id),
    FOREIGN KEY (diagnostic_id)
        REFERENCES parent_economics_diagnostic_manifests(diagnostic_id)
);

CREATE TABLE IF NOT EXISTS parent_economics_observations (
    diagnostic_id TEXT NOT NULL,
    source_attempt_id TEXT NOT NULL,
    decision_id TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL,
    primary_classification TEXT NOT NULL,
    observation_json TEXT NOT NULL,
    classification_json TEXT NOT NULL,
    PRIMARY KEY (diagnostic_id, source_attempt_id, decision_id),
    FOREIGN KEY (diagnostic_id)
        REFERENCES parent_economics_diagnostic_manifests(diagnostic_id)
);

CREATE TABLE IF NOT EXISTS parent_economics_diagnostic_aggregates (
    diagnostic_id TEXT NOT NULL,
    dimension TEXT NOT NULL,
    label TEXT NOT NULL,
    count INTEGER NOT NULL,
    PRIMARY KEY (diagnostic_id, dimension, label),
    FOREIGN KEY (diagnostic_id)
        REFERENCES parent_economics_diagnostic_manifests(diagnostic_id)
);

CREATE TABLE IF NOT EXISTS parent_economics_diagnostic_reports (
    report_id TEXT PRIMARY KEY,
    diagnostic_id TEXT NOT NULL UNIQUE,
    manifest_fingerprint TEXT NOT NULL,
    report_fingerprint TEXT NOT NULL,
    generated_at_ms INTEGER NOT NULL,
    verdict TEXT NOT NULL,
    report_json TEXT NOT NULL,
    FOREIGN KEY (diagnostic_id)
        REFERENCES parent_economics_diagnostic_manifests(diagnostic_id)
);

CREATE INDEX IF NOT EXISTS idx_parent_economics_observation_order
    ON parent_economics_observations(
        diagnostic_id, source_attempt_id, created_at_ms, decision_id
    );
