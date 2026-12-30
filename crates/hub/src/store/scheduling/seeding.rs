//! A fixture can put history before the first client connects. Later changes go through the chat's scheduler
//! so a resident chat and its readers see the same commit.

use hub_scheduling::{Disposition, Failure, PromptRecord, ScheduleControl, origin_of};
use protocol::client::chat_controls::ChatAgent;
use protocol::event::{ChatEvent, EventBody, TurnOutcome};
use protocol::model::{AgentConversationId, ChatId, Interaction, QueuedPrompt, Seq, StartedBy, Title, WorkspaceId};
use protocol::worker::executions::Intent;
use rusqlite::params;

use super::super::chats::capture;
use super::super::events::insert_scheduled;
use super::super::started_by::started_by_column;
use super::super::{Fact, NewChat, Store, StoreError, lock, text_of};
use super::Schedule;
use super::rows::append_prompt;
use super::turns::{turn_replied, turn_started};

pub enum ChatSeed {
    Title(Option<Title>),
    StartedBy(StartedBy),
    Closed(i64),
    Started(Option<i64>),
    Earlier(i64),
    Agent(Box<ChatAgent>),
    Interaction(Interaction),
    Queue { prompts: Vec<QueuedPrompt>, held: bool },
}

impl Store {
    /// A crash can leave a conversation on disk before the hub records its first `AgentInit`.
    pub fn recorded_conversation(
        path: &std::path::Path,
        chat: &ChatId,
    ) -> Result<Option<AgentConversationId>, StoreError> {
        let mut reader = super::super::schema::Database::File(path.to_owned()).read_only()?;
        let (conversation, _) = super::rows::read_conversation(&reader.transaction()?, chat)?;
        Ok(conversation.id)
    }

    /// A test can choose a timestamp and populate history in a workspace that's no longer open.
    pub fn seed_history(
        &self,
        workspace: &WorkspaceId,
        id: &ChatId,
        at: i64,
        events: &[(i64, EventBody)],
        interrupted: bool,
    ) -> Result<Vec<ChatEvent>, StoreError> {
        let fixture = protocol::fixtures::open_chat(id.as_str());
        let chat = NewChat {
            initial_title: None,
            id: id.clone(),
            workspace: workspace.clone(),
            by: StartedBy::Person,
            composer: fixture.composer,
            mode: fixture.agent.mode,
            conversation: None,
        };
        let title = events.iter().find_map(|(_, body)| {
            let EventBody::UserPrompt { prompt, .. } = body else { return None };
            Title::from_first_line(&prompt.text)
        });
        let previous = self.get_workspace(workspace)?.user_active_at_ms;
        {
            let mut writer = lock(&self.writer);
            let tx = writer.transaction()?;
            chat.insert(&tx, at, None)?;
            tx.execute(
                "UPDATE chats SET title = ? WHERE id = ?",
                params![title.as_ref().map(Title::as_str), id.as_str()],
            )?;
            tx.execute(
                "UPDATE chat_execution SET agent_opened = ? WHERE chat_id = ?",
                params![!events.is_empty(), id.as_str()],
            )?;
            tx.commit()?;
        }
        let history = self.seed_events(id, events)?;
        // A worker reports a live turn on today's clock. Keep the person's activity on the history's clock.
        self.seed_activity(&[(workspace, previous.max(Some(at)))], &[(id, Some(at))])?;
        let ended = history.iter().rev().find(|e| matches!(e.body, EventBody::TurnEnded { .. }));
        if interrupted || ended.is_some() {
            Schedule::new(id.clone()).change(self, |tx, id, _, saved| -> Result<(), StoreError> {
                if let Some(ChatEvent {
                    seq,
                    body: EventBody::TurnEnded { outcome, request_failed, started_at_ms, errors, .. },
                    ..
                }) = ended
                {
                    if let Some(at) = started_at_ms {
                        turn_started(tx, id, *at)?;
                    }
                    turn_replied(tx, id, *seq, *outcome, *request_failed)?;
                    tx.execute("UPDATE chats SET read_seq = reply_seq, unread_since = 0 WHERE id = ?", [id.as_str()])?;
                    if *outcome == TurnOutcome::Error {
                        saved.control = ScheduleControl::Failed { why: Failure::Turn { errors: errors.clone() } };
                    }
                }
                if interrupted {
                    saved.control = ScheduleControl::Failed { why: Failure::Interrupted };
                }
                Ok(())
            })?;
        }
        self.chat_changed(id, workspace, &[Fact::Record]);
        Ok(history)
    }

    pub(crate) fn seed_change(&self, chat: &mut Schedule, change: ChatSeed) -> Result<(), StoreError> {
        chat.change(self, |tx, id, _, saved| {
            let key = id.as_str();
            match change {
                ChatSeed::Title(title) => {
                    tx.execute(
                        "UPDATE chats SET title = ? WHERE id = ?",
                        params![title.as_ref().map(Title::as_str), key],
                    )?;
                    tx.changed(Fact::Title);
                }
                ChatSeed::StartedBy(by) => {
                    tx.execute("UPDATE chats SET started_by = ? WHERE id = ?", params![started_by_column(&by)?, key])?;
                }
                ChatSeed::Closed(at) => {
                    tx.execute("UPDATE chats SET closed_at_ms = ? WHERE id = ?", params![at, key])?;
                    tx.changed(Fact::Reading);
                }
                ChatSeed::Started(at) => {
                    tx.execute("UPDATE chats SET turn_started_at_ms = ? WHERE id = ?", params![at, key])?;
                }
                ChatSeed::Earlier(ms) => {
                    tx.execute("UPDATE chats SET created_at_ms = created_at_ms - ? WHERE id = ?", params![ms, key])?;
                }
                ChatSeed::Agent(agent) => seed_agent(tx, id, saved, *agent)?,
                ChatSeed::Interaction(to) => super::spoken::change(tx, id, saved, to)?,
                ChatSeed::Queue { prompts, held } => seed_queue(tx, id, saved, prompts, held)?,
            }
            Ok(())
        })
    }

    /// Logs the event at the time given, as the chat's current run said it.
    pub(crate) fn seed_event(&self, chat: &mut Schedule, ts_ms: i64, body: &EventBody) -> Result<Seq, StoreError> {
        chat.change(self, |tx, id, _, saved| insert_scheduled(tx, id, ts_ms, saved.run().map(|run| run.id), body, None))
    }
}

fn seed_agent(
    tx: &super::Commit<'_>,
    id: &ChatId,
    saved: &mut hub_scheduling::SavedSchedule,
    agent: ChatAgent,
) -> Result<(), StoreError> {
    let ChatAgent { selection, mode, account, .. } = agent;
    saved.conversation.agent = selection.agent;
    saved.mode = mode;
    tx.execute(
        "UPDATE chat_execution SET agent=?, model=?, effort=?, speed=?, mode=?, account_id=?, account_source=?,
        placed_automatically=?, needs_an_account=? WHERE chat_id=?",
        params![
            text_of(&selection.agent),
            selection.model.as_str(),
            text_of(&selection.effort),
            text_of(&selection.speed),
            serde_json::to_string(&mode)?,
            account.id.as_ref().map(protocol::model::AccountId::as_str),
            account.source.as_ref().map(text_of),
            account.placed_automatically,
            account.needs_an_account,
            id.as_str()
        ],
    )?;
    super::super::chats::seed_composer(tx, id)
}

fn seed_queue(
    tx: &super::Commit<'_>,
    id: &ChatId,
    saved: &mut hub_scheduling::SavedSchedule,
    prompts: Vec<QueuedPrompt>,
    held: bool,
) -> Result<(), StoreError> {
    let key = id.as_str();
    tx.execute(
        "DELETE FROM scheduled_prompts WHERE session_id = ?
            AND json_extract(disposition, '$.state') = 'queued'",
        [key],
    )?;
    saved.queue.retain(|record| record.disposition != Disposition::Queued);
    for item in prompts {
        let mut prompt = item.prompt;
        capture(tx, id, &mut prompt)?;
        let record = PromptRecord {
            id: item.client_msg_id,
            revision: item.revision,
            prompt,
            origin: origin_of(&item.from),
            from: item.from,
            device: None,
            compaction: item.compaction,
            intent: Intent::SeparateTurn,
            disposition: Disposition::Queued,
            logged: None,
        };
        append_prompt(tx, id, &record)?;
        saved.queue.push(record);
    }
    if held {
        saved.control = ScheduleControl::Stopped;
    }
    tx.changed(Fact::Queue);
    Ok(())
}
