//! The session's record holds what the run that's running claims only while it runs.

use protocol::event::EventBody;
use protocol::model::{RunCapabilities, RunId, SessionId};
use rusqlite::{Connection, params};

use super::StoreError;

/// Takes the exited run's claims off the session's record, so a client offers a chat with no agent what its kind
/// claims. An exit logged with no run is of whichever ran. *Unconfirmed.*
pub(super) fn clear_claims(
    conn: &Connection,
    session_id: &SessionId,
    run: Option<RunId>,
    body: &EventBody,
) -> Result<(), StoreError> {
    let EventBody::AgentExited { .. } = body else { return Ok(()) };
    conn.execute(
        "UPDATE chat_execution SET agent_capabilities = NULL
         WHERE chat_id = ?1 AND agent_capabilities IS NOT NULL
           AND (?2 IS NULL OR json_extract(agent_capabilities, '$.run') = ?2)",
        params![session_id.as_str(), run.map(|run| run.get().cast_signed())],
    )?;
    Ok(())
}

pub(super) fn set_claims(
    conn: &Connection,
    session_id: &SessionId,
    claims: &RunCapabilities,
) -> Result<(), StoreError> {
    conn.execute(
        "UPDATE chat_execution SET agent_capabilities = ?1 WHERE chat_id = ?2 AND agent_capabilities IS NOT ?1",
        params![serde_json::to_string(claims)?, session_id.as_str()],
    )?;
    Ok(())
}
