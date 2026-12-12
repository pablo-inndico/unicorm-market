//! Initialize or reopen a scoped Shadow writer under its physical file budget.
use super::*;

impl SqliteFlowLog {
    /// Install the run budget before any schema or index changes.
    pub fn open_bounded(
        path: &std::path::Path,
        settings: &v2_operation_settings::SharedOperationSnapshot,
    ) -> Result<Self, StoreError> {
        Retention::preflight(path, settings, Lane::Shadow)?;
        let connection = Connection::open(path)?;
        let policy = Retention::install(&connection, settings, Lane::Shadow)?;
        let slot = Connection::open(path)?;
        Retention::install(&slot, settings, Lane::Shadow)?;
        Self::initialize(connection, slot, settings.fingerprint(), Some(policy), true)
    }

    /// The log over two connections to the same database.
    ///
    /// # Errors
    /// When SQLite refuses to create a table.
    pub fn over(
        connection: Connection,
        slot: Connection,
        settings_fingerprint: u64,
    ) -> Result<Self, StoreError> {
        let retention = Retention::restore(&connection, Lane::Shadow)?;
        if retention.is_some() {
            Retention::restore(&slot, Lane::Shadow)?;
        }
        Self::initialize(connection, slot, settings_fingerprint, retention, false)
    }

    fn initialize(
        connection: Connection,
        slot: Connection,
        settings_fingerprint: u64,
        retention: Option<Retention>,
        configure: bool,
    ) -> Result<Self, StoreError> {
        if configure && let Some(policy) = &retention {
            policy.begin_schema(&connection)?;
            policy.begin_schema(&slot)?;
        }
        connection
            .execute(
                "CREATE TABLE IF NOT EXISTS entry_flow_record (
                   id INTEGER PRIMARY KEY AUTOINCREMENT, at_us INTEGER NOT NULL, observed_us INTEGER,
                   kind TEXT NOT NULL, source TEXT NOT NULL, side TEXT NOT NULL,
                   verdict TEXT NOT NULL, rules TEXT NOT NULL,
                   settings_fingerprint TEXT NOT NULL, detail TEXT NOT NULL)",
                [],
            )
            .map_err(database)?;
        let has_observed: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('entry_flow_record') WHERE name='observed_us')", [], |r| r.get(0))?;
        if !has_observed {
            connection.execute(
                "ALTER TABLE entry_flow_record ADD COLUMN observed_us INTEGER",
                [],
            )?;
        }
        Retention::schema(&connection, Lane::Shadow)?;
        flow_ledger::create(&connection)?;
        connection.execute(
            "CREATE INDEX IF NOT EXISTS ledger_at ON entry_flow_ledger(closed_at_us)",
            [],
        )?;
        durable::create(&connection)?;
        connection.execute("CREATE TABLE IF NOT EXISTS entry_flow_scope (slot INTEGER PRIMARY KEY CHECK(slot=1), identity TEXT NOT NULL)", []).map_err(database)?;
        let slot = SqlitePositionStore::new(slot)?;
        if configure && let Some(policy) = &retention {
            policy.configure(&connection)?;
            policy.finish_schema(&connection)?;
            policy.finish_schema(&slot.connection)?;
        }
        Ok(Self {
            connection,
            slot,
            retention,
            suspended: None,
            settings_fingerprint,
        })
    }

    /// Install limits on this optional run. An oversized old file is fenced for inspection.
    pub fn bound(&mut self, settings: &v2_operation_settings::SharedOperationSnapshot) {
        let result =
            Retention::install(&self.connection, settings, Lane::Shadow).and_then(|policy| {
                Retention::install(&self.slot.connection, settings, Lane::Shadow)?;
                policy.begin_schema(&self.connection)?;
                policy.configure(&self.connection)?;
                policy.finish_schema(&self.connection)?;
                Ok(policy)
            });
        match result {
            Ok(policy) => {
                self.retention = Some(policy);
                self.suspended = None;
            }
            Err(e) => self.suspended = Some(e.to_string()),
        }
    }
}
