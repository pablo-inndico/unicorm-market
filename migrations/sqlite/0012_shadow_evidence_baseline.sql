CREATE TABLE IF NOT EXISTS shadow_session_health_checkpoints (
    checkpoint_id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL,
    canonical_revision INTEGER NOT NULL,
    captured_at_ms INTEGER NOT NULL,
    checkpoint_kind TEXT NOT NULL,
    optional_audit_accepted_count INTEGER NOT NULL,
    optional_audit_loss_count INTEGER NOT NULL,
    optional_audit_coalesced_count INTEGER NOT NULL,
    latest_loss_cause TEXT,
    stale_incident_count INTEGER NOT NULL,
    degraded_incident_count INTEGER NOT NULL,
    lifecycle_reconciled_count INTEGER NOT NULL,
    lifecycle_unresolved_count INTEGER NOT NULL,
    final_interval_complete INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_shadow_health_session_revision
    ON shadow_session_health_checkpoints(session_id, canonical_revision, captured_at_ms);

CREATE TABLE IF NOT EXISTS shadow_evidence_reports (
    report_id TEXT PRIMARY KEY,
    schema_version TEXT NOT NULL,
    policy_version TEXT NOT NULL,
    policy_json TEXT NOT NULL,
    session_ids_json TEXT NOT NULL,
    window_start_ms INTEGER NOT NULL,
    window_end_ms INTEGER NOT NULL,
    source_high_water_marks_json TEXT NOT NULL,
    session_configuration_versions_json TEXT NOT NULL,
    generated_at_ms INTEGER NOT NULL,
    content_fingerprint TEXT NOT NULL,
    simulation_only INTEGER NOT NULL CHECK (simulation_only = 1),
    report_json TEXT NOT NULL,
    blockers_json TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_shadow_evidence_reports_generated
    ON shadow_evidence_reports(generated_at_ms DESC, report_id);
