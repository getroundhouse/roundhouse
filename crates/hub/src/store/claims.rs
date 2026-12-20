//! The session's record holds what the run that's running claims only while it runs.

use protocol::event::EventBody;
use protocol::model::{RunCapabilities, RunId, SessionId};
use rusqlite::{Connection, OptionalExtension, params};

use super::{OneValue, Store, StoreError, lock};

/// Takes the exited run's claims off the session's record, so a client offers a chat with no agent what its kind
/// claims. An exit the hub records with no run is of whichever ran, as at a start after the agent went with the
/// machine. Returns the run whose claims it took off. *Unconfirmed.*
pub(super) fn clear_claims(
    conn: &Connection,
    session_id: &SessionId,
    run: Option<RunId>,
    body: &EventBody,
) -> Result<Option<RunId>, StoreError> {
    let EventBody::AgentExited { .. } = body else { return Ok(None) };
    let params = params![session_id.as_str(), run.map(|run| run.get().cast_signed())];
    let held: Option<i64> = conn
        .query_row(
            "SELECT json_extract(agent_capabilities, '$.run') FROM chat_execution
             WHERE chat_id = ?1 AND agent_capabilities IS NOT NULL
               AND (?2 IS NULL OR json_extract(agent_capabilities, '$.run') = ?2)",
            params,
            OneValue::read,
        )
        .optional()?;
    let Some(held) = held else { return Ok(None) };
    conn.execute("UPDATE chat_execution SET agent_capabilities = NULL WHERE chat_id = ?", [session_id.as_str()])?;
    Ok(Some(RunId::new(held.cast_unsigned())))
}

/// Returns whether the record didn't hold them already.
pub(super) fn set_claims(
    conn: &Connection,
    session_id: &SessionId,
    claims: &RunCapabilities,
) -> Result<bool, StoreError> {
    let changed = conn.execute(
        "UPDATE chat_execution SET agent_capabilities = ?1 WHERE chat_id = ?2 AND agent_capabilities IS NOT ?1",
        params![serde_json::to_string(claims)?, session_id.as_str()],
    )?;
    Ok(changed > 0)
}

impl Store {
    /// Records a run's claims, for a run found running without a start to record them with, such as one a hub carries
    /// on with. Returns whether the record didn't hold them already.
    pub fn set_claims(&self, session_id: &SessionId, claims: &RunCapabilities) -> Result<bool, StoreError> {
        set_claims(&lock(&self.writer), session_id, claims)
    }

    /// Takes the claims off every session not in `running`, which a hub learns as it starts, since an agent that went
    /// while no hub was there left no exit to take them off.
    pub fn clear_claims_but(&self, running: &[SessionId]) -> Result<(), StoreError> {
        let running = serde_json::to_string(running)?;
        lock(&self.writer).execute(
            "UPDATE chat_execution SET agent_capabilities = NULL
             WHERE agent_capabilities IS NOT NULL AND chat_id NOT IN (SELECT value FROM json_each(?))",
            [running],
        )?;
        Ok(())
    }
}
