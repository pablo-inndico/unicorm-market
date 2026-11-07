CREATE TABLE IF NOT EXISTS raw_event_retention_policies (
    policy_key TEXT PRIMARY KEY,
    dataset_slug TEXT NOT NULL,
    lifecycle TEXT NOT NULL,
    max_age_hours INTEGER,
    max_partitions INTEGER,
    updated_at_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS raw_event_metadata (
    raw_event_id TEXT PRIMARY KEY,
    event_type TEXT NOT NULL,
    symbol TEXT NOT NULL,
    observed_at_ms INTEGER NOT NULL,
    received_at_ms INTEGER,
    payload_ref TEXT NOT NULL,
    provenance_source TEXT NOT NULL,
    source_event_id TEXT,
    source_version TEXT,
    book_side TEXT,
    book_change_cause TEXT NOT NULL,
    cause_known INTEGER NOT NULL CHECK (cause_known IN (0, 1)),
    sequence INTEGER,
    retention_policy TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_raw_event_metadata_symbol_time
    ON raw_event_metadata(symbol, observed_at_ms);

CREATE INDEX IF NOT EXISTS idx_raw_event_metadata_source_cause
    ON raw_event_metadata(provenance_source, book_change_cause);

CREATE INDEX IF NOT EXISTS idx_raw_event_retention_dataset
    ON raw_event_retention_policies(dataset_slug);
