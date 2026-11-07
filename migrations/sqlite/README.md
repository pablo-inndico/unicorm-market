# SQLite Migrations

This folder stores ordered operational-schema migrations for the local-first runtime.

Rules for this directory:

- Keep migrations append-only.
- Use zero-padded numeric prefixes.
- Preserve reproducibility fields for decisions, risks, feature snapshots, and simulations.
- Keep raw-event payloads in high-volume datasets; SQLite stores only lineage and `payload_ref` metadata.
- Represent an unproven book-change attribution as `unknown`, never as an inferred cancel or execution.
- Do not store secrets in schema defaults or seed scripts.
