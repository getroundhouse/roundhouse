//! The words of a subagent that its report says again.

use protocol::model::{SessionId, SubagentId};
use rusqlite::{Transaction, params};

use crate::store::subagents::repeated_by;
use crate::store::{ByColumn, Columns, StoreError, columns};

columns! { struct Reported { rowid, session_id, id, report = "CAST(report AS BLOB)" } }

pub(super) fn find_repeated(tx: &Transaction<'_>) -> Result<(), StoreError> {
    tx.execute_batch("ALTER TABLE subagents ADD COLUMN report_repeats TEXT NOT NULL DEFAULT '[]'")?;
    let mut query =
        tx.prepare(&format!("SELECT {} FROM subagents WHERE report IS NOT NULL AND id IS NOT NULL", Reported::LIST))?;
    let c = Reported::at(0);
    let reported = query
        .query_map([], |row| {
            let of = (SessionId::from(row.at::<String>(c.session_id)?), SubagentId::from(row.at::<String>(c.id)?));
            Ok((row.at::<i64>(c.rowid)?, of, row.at::<Vec<u8>>(c.report)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (rowid, (session, subagent), report) in reported {
        let repeated = repeated_by(&String::from_utf8_lossy(&report), tx, &session, &subagent)?;
        if !repeated.is_empty() {
            tx.prepare_cached("UPDATE subagents SET report_repeats=? WHERE rowid=?")?
                .execute(params![serde_json::to_string(&repeated)?, rowid])?;
        }
    }
    Ok(())
}
