use hub_scheduling::{Agents, Disposition, Facts, InMemory, PromptPlan, Scheduled, Stream};
use protocol::client::chat_controls::{ChatAccount, ChatActivity, ChatAgent, ChatControlState};
use protocol::model::{ChatId, ClientMessageId, RunCapabilities};
use protocol::prompt::ModelSelection;
use protocol::worker::executions::Intent;
use rusqlite::Transaction;

use super::scheduling::schedule_with_queue;
use super::{
    ByColumn, Columns, Scan, Store, StoreError, columns, json_at, maybe_text_at, required_json_at, rev_of, text_at,
};

columns! {
    struct Controls {
        workspace_id, composer, model, effort, speed, account_id, account_source, placed_automatically, needs_an_account,
        rev, turn_started_at_ms
    }
}

impl Store {
    /// All durable fields, including the queue and the run that supplies capabilities, come from one snapshot.
    pub(crate) fn control_state(
        &self,
        scan: &Scan,
        id: &ChatId,
        memory: &InMemory,
        agents: &Agents,
        stream: Stream,
    ) -> Result<Option<ChatControlState>, StoreError> {
        let mut reader = self.reader_for(scan).ok_or(StoreError::ListExpired)?;
        let tx = reader.transaction()?;
        let c = Controls::at(0);
        let query =
            format!("SELECT {} FROM chats LEFT JOIN chat_execution ON chat_id = id WHERE id = ?", Controls::LIST);
        let mut statement = tx.prepare_cached(&query)?;
        let mut rows = statement.query([id.as_str()])?;
        let Some(row) = rows.next()? else { return Ok(None) };
        let saved = schedule_with_queue(&tx, id, candidates(&tx, id)?)?;
        let facts = Facts { saved: &saved, memory, agents, stream };
        let (delivery, stale) = (facts.delivery(), facts.stale());
        let (status, turn) = (saved.status(), saved.turn());
        let has_tasks = saved.execution.as_ref().is_some_and(|execution| !execution.tasks.is_empty());
        let run = saved.execution.and_then(|execution| execution.run);
        let capabilities = run.and_then(|run| run.capabilities.map(|claims| RunCapabilities::new(run.id, claims)));
        Ok(Some(ChatControlState {
            id: id.clone(),
            rev: rev_of(row, c.rev)?,
            workspace_id: row.at::<String>(c.workspace_id)?.into(),
            composer: required_json_at(row, c.composer)?,
            interaction: saved.interaction,
            delivery,
            agent: ChatAgent {
                selection: ModelSelection {
                    agent: saved.conversation.agent,
                    model: text_at(row, c.model)?,
                    effort: text_at(row, c.effort)?,
                    speed: text_at(row, c.speed)?,
                },
                mode: saved.mode,
                capabilities,
                account: ChatAccount {
                    id: row.at::<Option<String>>(c.account_id)?.map(Into::into),
                    source: maybe_text_at(row, c.account_source)?,
                    placed_automatically: row.at(c.placed_automatically)?,
                    needs_an_account: row.at(c.needs_an_account)?,
                },
            },
            activity: ChatActivity {
                status,
                stale,
                turn,
                has_tasks,
                turn_started_at_ms: row.at(c.turn_started_at_ms)?,
            },
        }))
    }
}

struct Candidate {
    id: ClientMessageId,
    intent: Intent,
    disposition: Disposition,
    selection: Option<ModelSelection>,
    has_files: bool,
    compaction: bool,
}

impl Scheduled for Candidate {
    fn plan(&self) -> PromptPlan<'_> {
        PromptPlan {
            id: &self.id,
            intent: self.intent,
            disposition: &self.disposition,
            selection: self.selection.as_ref(),
            has_files: self.has_files,
            compaction: self.compaction,
        }
    }
}

columns! {
    struct CandidateColumns {
        id, intent, disposition,
        selection = "json_extract(prompt, '$.selection')",
        has_files = "coalesce(json_array_length(prompt, '$.attachments'), 0) > 0",
        compaction = "compaction IS NOT NULL"
    }
}

/// The scheduler needs the first queued and pending prompts, plus any compaction behind them.
/// Pick their rows before SQLite looks inside a prompt.
fn candidates(tx: &Transaction<'_>, id: &ChatId) -> Result<Vec<Candidate>, StoreError> {
    let query = format!(
        "SELECT {} FROM scheduled_prompts WHERE rowid IN (
            (SELECT rowid FROM scheduled_prompts WHERE session_id = ?1
                AND json_extract(disposition, '$.state') = 'queued' ORDER BY position LIMIT 1),
            (SELECT rowid FROM scheduled_prompts WHERE session_id = ?1
                AND json_extract(disposition, '$.state') = 'pending' ORDER BY position LIMIT 1),
            (SELECT rowid FROM scheduled_prompts INDEXED BY queued_compactions WHERE session_id = ?1
                AND json_extract(disposition, '$.state') = 'queued' AND compaction IS NOT NULL LIMIT 1)
        ) ORDER BY position",
        CandidateColumns::LIST
    );
    let c = CandidateColumns::at(0);
    let mut statement = tx.prepare_cached(&query)?;
    let prompts = statement.query_map([id.as_str()], |row| {
        Ok(Candidate {
            id: row.at::<String>(c.id)?.into(),
            intent: text_at(row, c.intent)?,
            disposition: required_json_at(row, c.disposition)?,
            selection: json_at(row, c.selection)?,
            has_files: row.at(c.has_files)?,
            compaction: row.at(c.compaction)?,
        })
    })?;
    Ok(prompts.collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use hub_scheduling::Timing;
    use hub_scheduling::testing::{another_agent, claude, codex, idle, running, submission};
    use protocol::client::chat_controls::{ChatStatus, Waiting};
    use protocol::client::window::{PromptState, SentPrompt};
    use protocol::event::{AgentTask, TaskKind};
    use protocol::fixtures::{approval_request, image, to_run};
    use protocol::model::{AskingToCompact, DraftToKeep, OpenApproval, QueuedCompaction, RunId, Seq};
    use protocol::prompt::{ComposerSelection, SelectionOrigin};
    use protocol::worker::executions::{Execution, Foreground, WorkerEvent};

    use super::*;
    use crate::store::tests::{chat_meta, control_state, store_with_chat, with_scan};
    use crate::store::{AddedBy, FromWorker, Report, Schedule};

    #[test]
    fn reopening_a_chat_keeps_the_saved_choice_distinct_from_the_run_and_queued_work() {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_chat(dir.path());
        let mut schedule = Schedule::new("s".into());
        let first = control_state(&store, &"s".into());
        let composer = ComposerSelection { selection: another_agent(), origin: SelectionOrigin::Manual };
        let event = |position, execution| rrpc::Event {
            method: String::new(),
            source: rrpc::SourceId { source: [1; 16], generation: [1; 16] },
            position,
            value: WorkerEvent::ExecutionChanged(Box::new(execution)),
        };
        let idle = event(1, Execution::without_an_agent());
        assert_eq!(
            store.record_worker_event(&mut schedule, &idle, FromWorker::default()).unwrap(),
            crate::store::Report::Recorded
        );
        store.submit_prompt(&mut schedule, &submission("later", Timing::Later)).unwrap();
        let sent = store.submit_prompt(&mut schedule, &submission("now", Timing::Now)).unwrap();
        store.hand_over(&mut schedule, &"now".into(), None).unwrap().unwrap();
        let mut execution = running();
        execution.foreground = Foreground::WaitingApproval { turn: 1 };
        execution.tasks.push(AgentTask::new("command", TaskKind::Command));
        let active = event(2, execution.clone());
        assert_eq!(store.record_worker_event(&mut schedule, &active, FromWorker::default()).unwrap(), Report::Recorded);
        let request = approval_request("ask", to_run("ls")).into();
        store.log(&mut schedule, &request).unwrap();
        let seq = store.end_of_log(&first.id).unwrap();
        store.set_draft(&first.id, &DraftToKeep::new("another"), None).unwrap();
        store.write_composer(&first.id, &composer, None).unwrap();
        store.mark_read(&first.id, Seq::FIRST).unwrap();
        drop(store);

        let store = Store::open(&dir.path().join("hub.db"), &dir.path().join("backups")).unwrap();
        let chat = control_state(&store, &"s".into());
        assert_eq!(chat.workspace_id, first.workspace_id);
        assert_eq!(store.draft(&chat.id).text, "another");
        assert_eq!(chat.composer, composer);
        assert_eq!(chat.agent.selection, first.agent.selection);
        assert_eq!(store.activity(&chat.id).unwrap().approvals, [OpenApproval { seq, approval_id: "ask".into() }]);
        assert_eq!(chat.activity.status, ChatStatus::WaitingApproval);
        assert!(chat.activity.stale);
        assert!(chat.activity.has_tasks);
        assert_eq!(chat.activity.turn, execution.turn());
        let run = execution.run.unwrap();
        assert_eq!(chat.agent.capabilities, Some(RunCapabilities::new(run.id, run.capabilities.unwrap())));
        assert_eq!(chat_meta(&store, &chat.id).reading.read_seq, Seq::FIRST);
        assert!(chat.delivery.has_pending);
        let queue = with_scan(|scan| store.prompt_queue(scan, &chat.id, None)).unwrap();
        let [later] = &queue.rows[..] else { panic!("{queue:?}") };
        assert_eq!(later.client_msg_id.as_str(), "later");
        assert_eq!(later.selection.as_deref(), Some(&chat.agent.selection));
        let pending = SentPrompt { id: "now".into(), logged: sent.at.unwrap(), state: PromptState::Uncertain };
        assert_eq!(store.sent_prompts(&chat.id, &InMemory::default()).unwrap(), [pending]);
    }

    #[test]
    fn controls_explain_the_same_wait_as_dispatch_without_reading_prompt_bodies() {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_chat(dir.path());
        let chat = "s".into();
        store.hears("s", WorkerEvent::ExecutionChanged(Box::new(idle())));
        store.hears("s", WorkerEvent::ConversationOpened { run: RunId::new(1), opened: Box::default() });
        let agents = Agents::new([claude(), codex()].into());
        let memory = InMemory::default();
        let stream = Stream::CaughtUp;
        let controls =
            || with_scan(|scan| store.control_state(scan, &chat, &memory, &agents, stream)).unwrap().unwrap().delivery;
        let dispatch = || {
            let saved = store.saved_schedule(&chat).unwrap();
            Facts { saved: &saved, memory: &memory, agents: &agents, stream }.delivery()
        };
        let mut later = submission("later", Timing::Later);
        later.prompt.selection = Some(Box::new(another_agent()));
        store.sends("s", &later);
        store.sends("s", &submission("behind", Timing::Later));
        let mut compact = submission("compact", Timing::Later);
        compact.compaction = Some(QueuedCompaction { keeping: None });
        store.sends("s", &compact);

        let queued = controls();
        assert_eq!(queued, dispatch());
        assert!(!queued.has_pending);
        assert_eq!(queued.compacting, AskingToCompact::QueuedAlready);
        assert_eq!(queued.waiting, Some(Waiting::Login));

        let mut now = submission("now", Timing::Now);
        let file = store.add_attachment(&chat, &image("file"), AddedBy::Client).unwrap();
        now.prompt.files.push(file.id);
        store.sends("s", &now);
        store.sends("s", &submission("second", Timing::Now));
        let expected = dispatch();
        assert!(expected.has_pending);
        assert_eq!(expected.waiting, Some(Waiting::Files));

        store
            .holding_writes()
            .execute_batch(
                "UPDATE scheduled_prompts SET prompt = json_set(prompt, '$.text', NULL), source = 'broken';
                 UPDATE scheduled_prompts SET prompt = json_set(prompt, '$.attachments[0]', NULL) WHERE id = 'now';
                 UPDATE scheduled_prompts SET prompt = 'broken' WHERE id IN ('behind', 'second');",
            )
            .unwrap();
        assert!(store.saved_schedule(&chat).is_err());
        assert_eq!(controls(), expected);
        let risks = store.work_at_risk(&"w".into(), &[chat.clone()].into()).unwrap();
        assert_eq!(risks, [(chat.clone(), crate::lifecycle::Work::Prompt)]);
    }

    #[test]
    fn an_unreadable_draft_never_looks_empty() {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_chat(dir.path());
        for column in ["draft", "decision_draft"] {
            store.holding_writes().execute(&format!("UPDATE chats SET {column} = 'broken'"), []).unwrap();
            assert_eq!(control_state(&store, &"s".into()).id.as_str(), "s");
            let result = with_scan(|scan| {
                if column == "draft" {
                    store.composer_draft(scan, &"s".into()).map(|_| ())
                } else {
                    store.decision_for(scan, &"s".into(), &"ask".into()).map(|_| ())
                }
            });
            assert!(matches!(result, Err(StoreError::Database(_))));
            store.holding_writes().execute(&format!("UPDATE chats SET {column} = NULL"), []).unwrap();
        }
    }
}
