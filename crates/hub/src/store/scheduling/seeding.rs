//! Tests describe a chat by its record. This gives the chat the schedule that such a record would come from, so what
//! the hub decides from one and shows from the other agree.

use protocol::event::EventBody;
use protocol::model::{QueuedPrompt, RunId, Seq, Session, SessionStatus};
use protocol::prompt::ModelSelection;
use protocol::worker::sessions::{AgentRun, Execution, Foreground, Input, Intent};

use super::super::events::insert_scheduled;
use super::super::sessions::{rewrite_on, session_on};
use super::super::{Store, StoreError};
use super::Schedule;
use super::rows::{append_prompt, read_session};
use crate::scheduling::{Disposition, Failure, PromptRecord, SessionControl};

impl Store {
    /// Writes every column of the chat's record as it's given. Prompts on their way stay as they are, since the record
    /// only says which are queued. What its worker said stays too, unless the record says it changed. The log's end
    /// never moves back, since the worker can have said more after the record was read.
    pub(crate) fn seed_session(&self, chat: &mut Schedule, session: &Session) -> Result<(), StoreError> {
        chat.change(self, |tx, id, _, saved| {
            let before = session_on(tx, id)?.session;
            let last_seq = session.last_seq.max(before.last_seq);
            rewrite_on(tx, &Session { last_seq, ..session.clone() })?;
            tx.execute(
                "DELETE FROM scheduled_prompts WHERE session_id = ? AND json_extract(disposition, '$.state') = 'queued'",
                [id.as_str()],
            )?;
            for queued in &session.queued {
                append_prompt(tx, id, &record_of(queued, session))?;
            }
            *saved = read_session(tx, id)?;
            saved.control = control_of(session);
            let execution = execution_of(session);
            if saved.execution.is_none() || execution != execution_of(&before) {
                let gone = || saved.execution.is_some().then(Execution::without_an_agent);
                saved.execution = execution.or_else(gone);
            }
            Ok(())
        })
    }

    /// Logs the event at the time given, as the chat's current run said it.
    pub(crate) fn seed_event(&self, chat: &mut Schedule, ts_ms: i64, body: &EventBody) -> Result<Seq, StoreError> {
        chat.change(self, |tx, id, _, saved| insert_scheduled(tx, id, ts_ms, saved.run().map(|run| run.id), body, None))
    }
}

fn record_of(queued: &QueuedPrompt, session: &Session) -> PromptRecord {
    let mut prompt = queued.prompt.clone();
    prompt.selection.get_or_insert_with(|| Box::new(ModelSelection::execution(session)));
    PromptRecord {
        id: queued.client_msg_id.clone(),
        prompt,
        from: queued.from.clone(),
        origin: queued.intent().origin,
        compaction: queued.compaction.clone(),
        intent: Intent::SeparateTurn,
        disposition: Disposition::Queued,
        logged: None,
    }
}

fn control_of(session: &Session) -> SessionControl {
    if session.status == SessionStatus::Interrupted {
        SessionControl::Failed { why: Failure::Interrupted }
    } else if session.queue_held {
        SessionControl::Stopped
    } else {
        SessionControl::Active
    }
}

/// What the chat's worker would report. `None` if the record has nothing of an agent.
pub fn execution_of(session: &Session) -> Option<Execution> {
    let known = session.agent_capabilities.as_ref();
    if known.is_none() && !session.status.is_active() && session.background_tasks.is_empty() {
        return None;
    }
    let run = AgentRun {
        id: known.map_or_else(|| RunId::new(1), |known| known.run),
        selection: ModelSelection::execution(session),
        capabilities: known.map(|known| (*known.claims).clone()),
        mode: session.mode,
        interaction: session.interaction.mode(),
        pid: None,
    };
    let (foreground, input) = match session.status {
        SessionStatus::Running => (Foreground::Running { turn: None }, Input::Ready),
        SessionStatus::WaitingApproval => (Foreground::WaitingApproval { turn: None }, Input::Unavailable),
        SessionStatus::Idle | SessionStatus::Interrupted | SessionStatus::Background | SessionStatus::Unknown => {
            (Foreground::Idle, Input::Ready)
        }
    };
    Some(Execution { run: Some(run), foreground, input, tasks: session.background_tasks.clone() })
}

#[cfg(test)]
mod tests {
    use protocol::fixtures::events::user_prompt;

    use super::*;
    use crate::store::tests::store_with_session;

    #[test]
    fn a_record_read_before_the_worker_said_more_leaves_the_logs_end() {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_session(dir.path());
        let stale = store.get_session(&"s".into()).unwrap().session;
        let mut chat = Schedule::new(stale.id.clone());
        let said = store.seed_event(&mut chat, 1, &user_prompt("Later")).unwrap();

        store.seed_session(&mut chat, &stale).unwrap();

        assert!(said > stale.last_seq);
        assert_eq!(store.get_session(&stale.id).unwrap().session.last_seq, said);
    }
}
