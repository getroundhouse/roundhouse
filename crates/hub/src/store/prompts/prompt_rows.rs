use protocol::event::EventBody;
use protocol::model::{Seq, SessionId};
use rusqlite::{Connection, params};

use super::super::follows::Judged;
use super::super::starts::prompt_settled_on;
use super::super::{ByColumn, Columns, OneValue, Store, StoreError, columns, lock};

/// Notes how `body`, recorded at `at_ms`, changes the session's waiting prompts, in the transaction that records it,
/// and returns them if it changed them. A prompt waits until a `PromptTaken` or `PromptDropped` names it, which ends
/// the follow of the start it was sent for, if it was a start's, telling what that told.
pub(in super::super) fn note_prompts(
    conn: &Connection,
    id: &SessionId,
    (seq, at_ms): (Seq, i64),
    body: &EventBody,
) -> Result<(Option<Vec<Seq>>, Judged), StoreError> {
    let settled = if let EventBody::PromptTaken { prompt } = body {
        Some((*prompt, true))
    } else if let EventBody::PromptDropped { prompt } = body {
        Some((*prompt, false))
    } else if matches!(body, EventBody::UserPrompt { .. } | EventBody::CompactionAsked { .. }) {
        None
    } else {
        return Ok((None, Judged::default()));
    };
    let json: String = conn.query_row("SELECT untaken FROM sessions WHERE id = ?", [id.as_str()], OneValue::read)?;
    let mut untaken: Vec<Seq> = serde_json::from_str(&json)?;
    match settled {
        None => untaken.push(seq),
        Some((prompt, _)) if untaken.contains(&prompt) => untaken.retain(|waiting| *waiting != prompt),
        // Settled already, as a prompt dropped with a lost worker and then taken by the agent after it.
        Some(_) => return Ok((None, Judged::default())),
    }
    conn.execute(
        "UPDATE sessions SET untaken = ? WHERE id = ?",
        params![serde_json::to_string(&untaken)?, id.as_str()],
    )?;
    let told = match settled {
        Some((prompt, taken)) => prompt_settled_on(conn, id, prompt, taken, at_ms)?,
        None => Judged::default(),
    };
    Ok((Some(untaken), told))
}

impl Store {
    /// Oldest first.
    pub fn untaken_prompts(&self) -> Result<Vec<(SessionId, Vec<Seq>)>, StoreError> {
        let conn = lock(&self.reader);
        columns! {
            struct UntakenColumns { id, untaken }
        }
        let c = UntakenColumns::at(0);
        let mut statement =
            conn.prepare(&format!("SELECT {} FROM sessions WHERE untaken <> '[]'", UntakenColumns::LIST))?;
        let rows = statement
            .query_map([], |row| Ok((SessionId::from(row.at::<String>(c.id)?), row.at::<String>(c.untaken)?)))?;
        let mut untaken = Vec::new();
        for row in rows {
            let (id, json) = row?;
            untaken.push((id, serde_json::from_str(&json)?));
        }
        Ok(untaken)
    }
}
