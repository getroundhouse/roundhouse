//! The calls an agent made about commands on connected computers, turned into the hub's own record of each command. An
//! event with more than one block is left as it is.

use std::collections::{BTreeSet, HashSet};

use protocol::capability::calls::Call;
use protocol::computer::{CommandTold, CommandToolName, Refusal, ToldState};
use protocol::event::{CommandEnd, ContentBlock, EventBody, Printed};
use protocol::model::{Seq, SessionId};
use protocol::worker::TOOLS_SERVER;
use rusqlite::{Transaction, params};
use transcript::calls::command_told;

use crate::store::events::backfill::rebuild;
use crate::store::{ByColumn, Columns, StoreError, columns, json_at, seq_column, seq_of};

/// 20 December 2026. No agent could run one before then, and most of a log is older.
const FIRST_MS: i64 = 1_797_724_800_000;

const BY_ID: &str = "CREATE INDEX command_by_id ON events(session_id,
    CASE WHEN json_valid(body) THEN json_extract(body,'$.id') END, seq)
    WHERE kind='command_asked';";

columns! { struct Answer { session_id = "e.session_id", seq = "e.seq", body = "e.body" } }

pub(super) fn record(tx: &Transaction<'_>) -> Result<(), StoreError> {
    let mut asked = HashSet::new();
    let mut chats = BTreeSet::new();
    for (chat, answer, told) in answers(tx)? {
        let Some((call, tool)) = call_answered(tx, &chat, answer)? else { continue };
        let id = told.command_id.clone();
        let asks = EventBody::CommandAsked { id: id.clone(), on: told.computer.clone(), command: told.command.clone() };
        match (tool, since(told)) {
            // The call draws nothing, so what it came back with can stand for the command.
            (CommandToolName::Run, None) => replace(tx, &chat, answer, &asks)?,
            (CommandToolName::Run, Some(since)) => {
                replace(tx, &chat, call, &asks)?;
                replace(tx, &chat, answer, &since)?;
            }
            (CommandToolName::Watch | CommandToolName::Stop, Some(since))
                if asked.contains(&(chat.clone(), id.clone())) =>
            {
                replace(tx, &chat, answer, &since)?;
            }
            (CommandToolName::Watch | CommandToolName::Stop, _) => continue,
        }
        asked.insert((chat.clone(), id));
        chats.insert(chat);
    }
    tx.execute_batch(BY_ID)?;
    chats.iter().try_for_each(|chat| rebuild(tx, chat))
}

/// Each answer that names a command, oldest first in each chat.
fn answers(tx: &Transaction<'_>) -> Result<Vec<(SessionId, Seq, CommandTold)>, StoreError> {
    let mut select = tx.prepare(&format!(
        "SELECT {} FROM chats c CROSS JOIN events e INDEXED BY events_by_kind ON e.session_id=c.id
         WHERE c.updated_at_ms>=?1 AND e.kind='agent_user' AND e.ts_ms>=?1 AND e.subagent IS NULL
         AND instr(e.body,'command_id')>0 ORDER BY e.session_id, e.seq",
        Answer::LIST
    ))?;
    let mut rows = select.query([FIRST_MS])?;
    let c = Answer::at(0);
    let mut answers = Vec::new();
    while let Some(row) = rows.next()? {
        let Some(EventBody::AgentUser { blocks, .. }) = json_at(row, c.body)? else { continue };
        let [ContentBlock::CallResult { output, .. }] = blocks.as_slice() else { continue };
        let Some(told) = command_told(output) else { continue };
        answers.push((SessionId::from(row.at::<String>(c.session_id)?), seq_of(row, c.seq)?, told));
    }
    Ok(answers)
}

fn call_answered(
    tx: &Transaction<'_>,
    chat: &SessionId,
    answer: Seq,
) -> Result<Option<(Seq, CommandToolName)>, StoreError> {
    columns! { struct Asking { seq = "e.seq", body = "e.body" } }
    let mut select = tx.prepare_cached(&format!(
        "SELECT {} FROM transcript_sources s CROSS JOIN events e ON e.session_id=s.session_id AND e.seq=s.seq
         WHERE s.session_id=? AND s.source_seq=? AND s.source_member=0 AND s.role='result'",
        Asking::LIST
    ))?;
    let c = Asking::at(0);
    let mut rows = select.query(params![chat.as_str(), seq_column(answer)])?;
    let Some(row) = rows.next()? else { return Ok(None) };
    let Some(EventBody::Assistant { blocks, .. }) = json_at(row, c.body)? else { return Ok(None) };
    let [ContentBlock::Call { call: Call::Mcp { server, tool, .. }, .. }] = blocks.as_slice() else { return Ok(None) };
    let tool = CommandToolName::named(tool).filter(|_| server.as_str() == TOOLS_SERVER);
    Ok(tool.map(|tool| seq_of(row, c.seq).map(|seq| (seq, tool))).transpose()?)
}

fn replace(tx: &Transaction<'_>, chat: &SessionId, seq: Seq, body: &EventBody) -> Result<(), StoreError> {
    tx.prepare_cached("UPDATE events SET kind=?, body=? WHERE session_id=? AND seq=?")?.execute(params![
        body.kind(),
        serde_json::to_string(body)?,
        chat.as_str(),
        seq_column(seq)
    ])?;
    Ok(())
}

/// `None` for one that hadn't started.
fn since(told: CommandTold) -> Option<EventBody> {
    let end = match told.state {
        ToldState::Starting | ToldState::WaitingForPerson => return None,
        ToldState::Running => return Some(EventBody::CommandStarted { id: told.command_id, folder: told.folder? }),
        ToldState::Finished => told.exit_code.map_or(CommandEnd::Unknown, |status| CommandEnd::Exited { status }),
        ToldState::Stopped => CommandEnd::Stopped,
        ToldState::TimedOut => CommandEnd::TimedOut,
        ToldState::DidntRun => match (told.code, told.message.strip_prefix("It couldn't start: ")) {
            (Some(refusal), _) => CommandEnd::Refused { refusal },
            (None, Some(why)) => CommandEnd::LaunchFailed { why: why.to_owned() },
            (None, None) => CommandEnd::CalledOff,
        },
        ToldState::Unknown if told.code == Some(Refusal::OutcomeUnknown) => {
            CommandEnd::Lost { started: told.message.starts_with("The command started.") }
        }
        ToldState::Unknown => CommandEnd::Unknown,
    };
    let printed = Printed { stdout: told.stdout, stderr: told.stderr, truncated: told.truncated };
    Some(EventBody::CommandEnded { id: told.command_id, end, printed })
}
