use rusqlite::Transaction;

use crate::store::{OneValue, StoreError};

/// Keep the IDs that workspaces already use, even for a provider missing from the old file.
/// Build logs survive removal, so only workspaces and live instances keep the provider in use.
pub(super) fn connections(tx: &Transaction<'_>) -> Result<(), StoreError> {
    tx.execute_batch(
        "CREATE TABLE machine_providers (
             id TEXT PRIMARY KEY NOT NULL,
             launch TEXT,
             settings TEXT NOT NULL DEFAULT '{}'
         );
         INSERT INTO machine_providers(id)
             SELECT 'local' UNION SELECT provider FROM workspaces UNION SELECT provider FROM instances
             UNION SELECT provider FROM project_machines;
         CREATE TABLE provider_configuration (
             singleton INTEGER PRIMARY KEY CHECK(singleton = 1),
             default_id TEXT NOT NULL REFERENCES machine_providers(id),
             workers TEXT NOT NULL
         );
         CREATE INDEX workspaces_by_provider ON workspaces(provider, project_id);
         CREATE INDEX instances_by_provider ON instances(provider);
         CREATE INDEX machines_by_provider ON project_machines(provider);",
    )?;
    // Both tables have cascading dependents. Adding the constraints in place keeps those rows and
    // their revisions intact with foreign keys enabled throughout the migration.
    let version: i64 = tx.pragma_query_value(None, "schema_version", OneValue::read)?;
    tx.pragma_update(None, "writable_schema", true)?;
    let changed = tx.execute(
        "UPDATE sqlite_schema SET sql=replace(sql, 'provider TEXT NOT NULL,',
            'provider TEXT NOT NULL REFERENCES machine_providers(id),')
         WHERE type='table' AND name IN ('workspaces','instances')
            AND instr(sql,'provider TEXT NOT NULL,') > 0",
        [],
    );
    tx.pragma_update(None, "writable_schema", false)?;
    if changed? != 2 {
        return Err(rusqlite::Error::InvalidQuery.into());
    }
    tx.pragma_update(None, "schema_version", version + 1)?;
    for table in ["workspaces", "instances"] {
        let linked: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_foreign_key_list(?) WHERE \"from\"='provider'
                 AND \"table\"='machine_providers')",
            [table],
            OneValue::read,
        )?;
        if !linked {
            return Err(rusqlite::Error::InvalidQuery.into());
        }
    }
    Ok(())
}

/// Store only the assignment. A removed account's ID must still mean blocked until the next
/// start, even when the hub now has a different default.
pub(super) const WORKER_LOGINS: &str = "
    CREATE TABLE worker_logins (
        workspace_id TEXT PRIMARY KEY NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
        machine INTEGER NOT NULL CHECK(machine IN (0,1)),
        account TEXT CHECK(machine=0 OR account IS NULL)
    );";
