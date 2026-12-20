use std::time::Instant;

use protocol::dialing::TicketSecret;
use protocol::model::{InstanceId, ProviderName};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use super::super::{ByColumn, Columns, OneValue, Store, StoreError, columns, lock, text_at, text_of};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InstanceStage {
    /// The hub is asking its provider to make it, or was when it stopped.
    Creating,
    Ready,
    /// The hub is asking its provider to destroy it, or was when it stopped.
    Destroying,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordedInstance {
    pub id: InstanceId,
    pub provider: ProviderName,
    pub stage: InstanceStage,
    pub created_at_ms: i64,
}

columns! {
    struct InstanceColumns { id, provider, stage, created_at_ms }
    written as InstanceValues
}

fn instance_from_row(row: &Row<'_>) -> rusqlite::Result<RecordedInstance> {
    let c = InstanceColumns::at(0);
    Ok(RecordedInstance {
        id: row.at::<String>(c.id)?.into(),
        provider: row.at::<String>(c.provider)?.into(),
        stage: text_at(row, c.stage)?,
        created_at_ms: row.at(c.created_at_ms)?,
    })
}

/// One already recorded is a mistake, such as two workspaces given one instance, and fails.
pub(in super::super) fn record_instance(
    conn: &Connection,
    id: &InstanceId,
    provider: &ProviderName,
    stage: InstanceStage,
    created_at_ms: i64,
) -> rusqlite::Result<()> {
    let values = InstanceValues {
        id: &id.as_str(),
        provider: &provider.as_str(),
        stage: &text_of(&stage),
        created_at_ms: &created_at_ms,
    };
    conn.execute(&format!("INSERT INTO instances {}", InstanceValues::INSERT), values.params())?;
    Ok(())
}

pub(crate) enum WorkerAdmission {
    Admitted(InstanceId),
    Invalid,
    Cancelled,
}

impl Store {
    /// Records the instance again as being made, once it's been destroyed, before its provider is asked to make it
    /// again. One still recorded fails.
    pub fn instance_creating(&self, id: &InstanceId, provider: &ProviderName) -> Result<(), StoreError> {
        record_instance(&lock(&self.writer), id, provider, InstanceStage::Creating, self.clock.now_ms())?;
        Ok(())
    }

    pub fn instance_made(&self, id: &InstanceId) -> Result<(), StoreError> {
        let (creating, ready) = (text_of(&InstanceStage::Creating), text_of(&InstanceStage::Ready));
        lock(&self.writer).execute(
            "UPDATE instances SET stage = ? WHERE id = ? AND stage = ?",
            params![ready, id.as_str(), creating],
        )?;
        Ok(())
    }

    /// Marks the instance as being destroyed before its provider is asked, so a destroy cut short is finished later.
    pub fn instance_destroying(&self, id: &InstanceId) -> Result<(), StoreError> {
        let destroying = text_of(&InstanceStage::Destroying);
        lock(&self.writer).execute("UPDATE instances SET stage = ? WHERE id = ?", params![destroying, id.as_str()])?;
        Ok(())
    }

    /// Records the instance's ticket before it's given to its provider. It replaces any unused ticket of the
    /// instance's, so only the newest admits one. False for an instance that isn't recorded or is being destroyed.
    pub fn instance_ticket(&self, id: &InstanceId, secret: &TicketSecret) -> Result<bool, StoreError> {
        let destroying = text_of(&InstanceStage::Destroying);
        let changed = lock(&self.writer).execute(
            "UPDATE instances SET ticket = ?1 WHERE id = ?2 AND stage != ?3",
            params![secret.as_str(), id.as_str(), destroying],
        )?;
        Ok(changed == 1)
    }

    /// A known key keeps its instance and leaves any replacement ticket untouched.
    pub(crate) fn admit_worker(
        &self,
        secret: &TicketSecret,
        key: &str,
        deadline: Instant,
    ) -> Result<WorkerAdmission, StoreError> {
        self.admit_worker_if(secret, key, deadline, |_| true, |_| {})
    }

    /// Decide whether to accept the dial and publish a successful admission under the same
    /// writer, in commit order. Neither callback may do I/O or call back into the store.
    pub(crate) fn admit_worker_if(
        &self,
        secret: &TicketSecret,
        key: &str,
        deadline: Instant,
        accept: impl FnOnce(&InstanceId) -> bool,
        committed: impl FnOnce(&InstanceId),
    ) -> Result<WorkerAdmission, StoreError> {
        let destroying = text_of(&InstanceStage::Destroying);
        // The blocking task itself can start late, even if the writer is now free.
        let Some(mut conn) = self.writer.try_lock_until(deadline) else { return Ok(WorkerAdmission::Cancelled) };
        if Instant::now() >= deadline {
            return Ok(WorkerAdmission::Cancelled);
        }
        let tx = conn.transaction()?;
        let again: Option<String> = tx
            .query_row(
                "SELECT id FROM instances WHERE worker_key = ?1 AND stage != ?2",
                params![key, destroying],
                OneValue::read,
            )
            .optional()?;
        let admitted = match again {
            Some(id) => Some(id),
            None => tx
                .query_row(
                    "UPDATE instances SET ticket = NULL, worker_key = ?1 WHERE ticket = ?2 AND stage != ?3 RETURNING id",
                    params![key, secret.as_str(), destroying],
                    OneValue::read,
                )
                .optional()?,
        };
        let Some(instance) = admitted.map(InstanceId::from) else { return Ok(WorkerAdmission::Invalid) };
        if !accept(&instance) || Instant::now() >= deadline {
            return Ok(WorkerAdmission::Cancelled);
        }
        tx.commit()?;
        committed(&instance);
        Ok(WorkerAdmission::Admitted(instance))
    }

    /// Those whose worker the hub admitted, which may still be running, and dial it again.
    pub fn instances_with_dialing_workers(&self) -> Result<Vec<InstanceId>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement = conn.prepare_cached("SELECT id FROM instances WHERE worker_key IS NOT NULL ORDER BY id")?;
        let rows = statement.query_map([], OneValue::read)?;
        Ok(rows.collect::<rusqlite::Result<Vec<String>>>()?.into_iter().map(InstanceId::from).collect())
    }

    /// Forgets the key of the instance's worker, so a hub that starts doesn't wait for it to dial again. The next
    /// worker there is admitted by its ticket.
    pub fn forget_dialing_worker(&self, id: &InstanceId) -> Result<(), StoreError> {
        lock(&self.writer).execute("UPDATE instances SET worker_key = NULL WHERE id = ?", [id.as_str()])?;
        Ok(())
    }

    /// Forgets the key of every instance's worker, as when the hub stops without leaving them for the next hub.
    pub fn forget_dialing_workers(&self) -> Result<(), StoreError> {
        lock(&self.writer).execute("UPDATE instances SET worker_key = NULL", [])?;
        Ok(())
    }

    /// Those with a worker that dials the hub, or a ticket a worker could dial with, so a hub that starts binds the
    /// endpoints they dial.
    pub fn providers_with_dialing_workers(&self) -> Result<Vec<ProviderName>, StoreError> {
        let conn = lock(&self.reader);
        let sql = "SELECT DISTINCT provider FROM instances WHERE ticket IS NOT NULL OR worker_key IS NOT NULL \
                   ORDER BY provider";
        let mut statement = conn.prepare_cached(sql)?;
        let rows = statement.query_map([], OneValue::read)?;
        Ok(rows.collect::<rusqlite::Result<Vec<String>>>()?.into_iter().map(ProviderName::from).collect())
    }

    /// It has been given a ticket, or the hub has admitted it. A local worker an earlier build left has neither, since
    /// it listens instead.
    pub fn instance_dials(&self, id: &InstanceId) -> Result<bool, StoreError> {
        let conn = lock(&self.reader);
        let sql =
            "SELECT EXISTS (SELECT 1 FROM instances WHERE id = ? AND (ticket IS NOT NULL OR worker_key IS NOT NULL))";
        Ok(conn.query_row(sql, [id.as_str()], OneValue::read)?)
    }

    pub fn instance_destroyed(&self, id: &InstanceId) -> Result<(), StoreError> {
        lock(&self.writer).execute("DELETE FROM instances WHERE id = ?", [id.as_str()])?;
        Ok(())
    }

    /// Returns the instances the last hub left being destroyed, as this one starts, before anything new is made. One
    /// it was making is marked to be destroyed too, since what it was for was left half-made.
    pub fn take_unfinished_instances(&self) -> Result<Vec<RecordedInstance>, StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        let (creating, destroying) = (text_of(&InstanceStage::Creating), text_of(&InstanceStage::Destroying));
        tx.execute("UPDATE instances SET stage = ?1 WHERE stage = ?2", params![destroying, creating])?;
        let unfinished = {
            let mut statement = tx.prepare_cached(&format!(
                "SELECT {} FROM instances WHERE stage = ? ORDER BY created_at_ms, id",
                InstanceColumns::LIST
            ))?;
            let rows = statement.query_map([&destroying], instance_from_row)?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        tx.commit()?;
        Ok(unfinished)
    }

    /// If it hasn't been destroyed.
    pub fn recorded_instance(&self, id: &InstanceId) -> Result<Option<RecordedInstance>, StoreError> {
        let conn = lock(&self.reader);
        conn.query_row(
            &format!("SELECT {} FROM instances WHERE id = ?", InstanceColumns::LIST),
            [id.as_str()],
            instance_from_row,
        )
        .optional()
        .map_err(StoreError::from)
    }

    /// Oldest first.
    pub fn recorded_instances(&self) -> Result<Vec<RecordedInstance>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement = conn
            .prepare_cached(&format!("SELECT {} FROM instances ORDER BY created_at_ms, id", InstanceColumns::LIST))?;
        let rows = statement.query_map([], instance_from_row)?;
        rows.collect::<rusqlite::Result<_>>().map_err(StoreError::from)
    }
}
