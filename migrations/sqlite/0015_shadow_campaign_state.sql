CREATE TABLE IF NOT EXISTS shadow_campaign_manifests (
    campaign_id TEXT PRIMARY KEY,
    manifest_fingerprint TEXT NOT NULL,
    manifest_json TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS shadow_campaign_attempts (
    campaign_id TEXT NOT NULL,
    sequence INTEGER NOT NULL,
    attempt_id TEXT NOT NULL,
    destination TEXT NOT NULL,
    status TEXT NOT NULL CHECK (
        status IN ('planned', 'running', 'complete', 'non_selectable', 'failed')
    ),
    started_at_ms INTEGER,
    terminal_at_ms INTEGER,
    detail TEXT,
    PRIMARY KEY (campaign_id, attempt_id),
    UNIQUE (campaign_id, sequence),
    UNIQUE (campaign_id, destination),
    FOREIGN KEY (campaign_id) REFERENCES shadow_campaign_manifests(campaign_id)
);
CREATE TABLE IF NOT EXISTS shadow_campaign_source_reports (
    campaign_id TEXT NOT NULL,
    attempt_id TEXT NOT NULL,
    report_id TEXT NOT NULL,
    report_fingerprint TEXT NOT NULL,
    manifest_fingerprint TEXT NOT NULL,
    report_schema_version TEXT NOT NULL,
    report_policy_version TEXT NOT NULL,
    configuration_fingerprint TEXT NOT NULL,
    session_id TEXT NOT NULL,
    window_start_ms INTEGER NOT NULL,
    window_end_ms INTEGER NOT NULL,
    final_canonical_revision INTEGER NOT NULL,
    attached_at_ms INTEGER NOT NULL,
    PRIMARY KEY (campaign_id, attempt_id),
    UNIQUE (campaign_id, report_id),
    FOREIGN KEY (campaign_id, attempt_id)
        REFERENCES shadow_campaign_attempts(campaign_id, attempt_id)
);
CREATE TABLE IF NOT EXISTS shadow_campaign_verdicts (
    verdict_id TEXT PRIMARY KEY,
    campaign_id TEXT NOT NULL,
    manifest_fingerprint TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('passed', 'continue', 'exhausted', 'blocked')),
    verdict_json TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL,
    FOREIGN KEY (campaign_id) REFERENCES shadow_campaign_manifests(campaign_id)
);
CREATE INDEX IF NOT EXISTS idx_shadow_campaign_attempt_order
    ON shadow_campaign_attempts(campaign_id, sequence);
CREATE INDEX IF NOT EXISTS idx_shadow_campaign_verdict_order
    ON shadow_campaign_verdicts(campaign_id, created_at_ms, verdict_id);
