use std::time::Instant;

use protocol::computer::{AccessId, ClientTarget, Grant, GrantId, Permissions};
use protocol::model::{DeviceId, SessionId};
use rusqlite::{Connection, Row, params};
use tokio::sync::watch;

use crate::store::{ByColumn, Columns, Scan, Store, StoreError, columns, current_rev, lock};

columns! {
    struct GrantColumns { id, chat_id, device, computer }
    written as GrantValues with { access }
}

fn grant_from(row: &Row<'_>) -> rusqlite::Result<Grant> {
    let c = GrantColumns::at(0);
    Ok(Grant {
        id: row.at::<String>(c.id)?.into(),
        chat: row.at::<String>(c.chat_id)?.into(),
        device: row.at::<String>(c.device)?.into(),
        computer: row.at(c.computer)?,
    })
}

/// Called as the chat closes, which its permissions last until.
pub(in crate::store) fn chat_closed_on(conn: &Connection, chat: &SessionId) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM computer_grants WHERE chat_id = ?", [chat.as_str()])?;
    Ok(())
}

impl Store {
    pub(crate) fn grant_changes(&self) -> watch::Receiver<()> {
        self.grant_changes.subscribe()
    }

    /// Replaces any earlier grant for the chat and computer. A late answer can't give a closed chat access.
    pub(crate) fn allow_on_computer(&self, grant: &Grant, access: &AccessId) -> Result<bool, StoreError> {
        let Grant { id, chat, device, computer } = grant;
        let kept = self.transaction(|tx| {
            if !tx
                .prepare_cached("SELECT 1 FROM chats WHERE id = ? AND closed_at_ms IS NULL")?
                .exists([chat.as_str()])?
            {
                return Ok(false);
            }
            tx.execute(
                "DELETE FROM computer_grants WHERE chat_id = ? AND device = ?",
                params![chat.as_str(), device.as_str()],
            )?;
            let row = GrantValues {
                id: &id.as_str(),
                chat_id: &chat.as_str(),
                device: &device.as_str(),
                access: &access.as_str(),
                computer,
            };
            tx.execute(&format!("INSERT INTO computer_grants {}", GrantValues::INSERT), row.params())?;
            Ok(true)
        })?;
        self.grant_changes.send_replace(());
        Ok(kept)
    }

    pub(crate) fn computer_allows(&self, chat: &SessionId, target: &ClientTarget) -> Result<bool, StoreError> {
        // On the writer, so one just revoked can't be read as still in force.
        let conn = lock(&self.writer);
        let mut allowed =
            conn.prepare_cached("SELECT 1 FROM computer_grants WHERE chat_id = ? AND device = ? AND access = ?")?;
        Ok(allowed.exists(params![chat.as_str(), target.device.as_str(), target.access.as_str()])?)
    }

    pub(crate) fn revoke_on_computer(
        &self,
        id: &GrantId,
        deadline: Instant,
        authorize: impl FnOnce() -> rrpc::Result<()>,
    ) -> Result<rrpc::Result<()>, StoreError> {
        let revoked = self.transaction_until(deadline, authorize, |tx| {
            tx.execute("DELETE FROM computer_grants WHERE id = ?", [id.as_str()])?;
            Ok(())
        })?;
        self.grant_changes.send_replace(());
        Ok(revoked)
    }

    /// Forgets what was allowed on the client, except under the access it gives now.
    pub(crate) fn forget_other_access(&self, device: &DeviceId, current: Option<&AccessId>) -> Result<(), StoreError> {
        let gone = self.transaction(|tx| {
            Ok(tx.execute(
                "DELETE FROM computer_grants WHERE device = ?1 AND access IS NOT ?2",
                params![device.as_str(), current.map(AccessId::as_str)],
            )?)
        })?;
        if gone > 0 {
            self.grant_changes.send_replace(());
        }
        Ok(())
    }

    pub(crate) fn computer_permissions(&self, scan: &Scan) -> Result<Permissions, StoreError> {
        let mut reader = self.reader_for(scan).ok_or(StoreError::ListExpired)?;
        let tx = reader.transaction()?;
        let through = current_rev(&tx)?.get();
        let list = format!("SELECT {} FROM computer_grants ORDER BY position", GrantColumns::LIST);
        let grants = tx.prepare_cached(&list)?.query_map([], grant_from)?.collect::<rusqlite::Result<_>>()?;
        Ok(Permissions { through, grants })
    }
}
