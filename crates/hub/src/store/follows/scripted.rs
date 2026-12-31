//! What happens to a chat in a test, saved as its owner would save it, without a worker or a hub.

use std::fmt::Debug;

use hub_scheduling::testing::running;
use protocol::capability::Claimed;
use protocol::capability::settings::Settings;
use protocol::event::{EventBody, TurnOutcome};
use protocol::model::{ChatId, ClientMessageId, RunId, Seq, StoppedBy, WorkspaceId};
use protocol::prompt::PromptFrom;
use protocol::worker::executions::{TurnEnd, TurnId, WorkerEvent};
use rrpc::{Event, SourceId};

use super::Judged;
use crate::lifecycle::{Evidence, Input};
use crate::scheduling::{Submission, Timing};
use crate::store::{Closing, Committed, FromWorker, Schedule, Store, StoreError};

impl Store {
    /// Wakes the chat's views, as its announcer would.
    pub(crate) fn publishes(&self, chat: &mut Schedule) -> Committed {
        let committed = chat.take_committed().unwrap_or_default();
        self.chat_changed(&chat.id, &self.chat(&chat.id).unwrap().workspace_id, &committed.facts);
        self.judged(&committed.told);
        committed
    }

    /// Saves `change` to the chat and publishes it.
    #[track_caller]
    pub(in crate::store) fn plays<T, E: Debug>(
        &self,
        chat: &str,
        change: impl FnOnce(&mut Schedule) -> Result<T, E>,
    ) -> Committed {
        let mut schedule = Schedule::new(chat.into());
        change(&mut schedule).unwrap();
        self.publishes(&mut schedule)
    }

    /// Has the chat's worker say that a turn is under way, unless it has said something already. The agent can ask
    /// questions.
    pub(crate) fn meets_its_worker(&self, chat: &str) {
        if self.saved_schedule(&chat.into()).unwrap().cursor.is_none() {
            let mut execution = running();
            let capabilities = execution.run.as_mut().and_then(|run| run.capabilities.as_mut());
            capabilities.expect("it has started").asking.chat_questions = Some(Claimed {});
            self.hears_next(chat, WorkerEvent::ExecutionChanged(Box::new(execution)));
        }
    }

    pub(crate) fn hears(&self, chat: &str, value: WorkerEvent) -> Committed {
        self.meets_its_worker(chat);
        self.hears_next(chat, value)
    }

    fn hears_next(&self, chat: &str, value: WorkerEvent) -> Committed {
        let event = self.worker_event(chat, value);
        self.plays(chat, |schedule| self.record_worker_event(schedule, &event, FromWorker::default()))
    }

    /// `value` as the next event the chat's worker sends.
    pub(crate) fn worker_event(&self, chat: &str, value: WorkerEvent) -> Event<WorkerEvent, u64> {
        let first = SourceId { source: [1; 16], generation: [1; 16] };
        let read = self.saved_schedule(&chat.into()).unwrap().cursor;
        let (source, read) = read.map_or((first, 0), |cursor| (cursor.source, cursor.through));
        Event { method: "Executions.events".into(), source, position: read + 1, value }
    }

    /// Hands `prompt` to the worker, which hasn't said whether its agent took it.
    pub(crate) fn hands_over(&self, chat: &str, prompt: &ClientMessageId) {
        self.meets_its_worker(chat);
        self.plays(chat, |schedule| {
            self.hand_over(schedule, prompt, None).map(|run| run.expect("it's next in the chat"))
        });
    }

    pub(crate) fn sends(&self, chat: &str, submission: &Submission) {
        self.plays(chat, |schedule| self.submit_prompt(schedule, submission));
    }

    /// The person changes the settings while no agent has to agree.
    pub(crate) fn configures(&self, chat: &ChatId, settings: &Settings) -> Result<(), StoreError> {
        let mut schedule = Schedule::new(chat.clone());
        self.configure(&mut schedule, settings, None)?;
        self.publishes(&mut schedule);
        Ok(())
    }

    fn runs_an_agent(&self, chat: &str) -> bool {
        self.saved_schedule(&chat.into()).unwrap().execution.is_some_and(|execution| execution.run.is_some())
    }

    pub(crate) fn stops(&self, chat: &str) -> Committed {
        let running = self.runs_an_agent(chat);
        self.plays(chat, |schedule| self.stop_chat(schedule, StoppedBy::Person, running))
    }

    pub(crate) fn closes(&self, chat: &str, close: bool) -> Committed {
        let running = self.runs_an_agent(chat);
        self.plays(chat, |schedule| {
            if close { self.close_chat(schedule, Closing::Anyway, running) } else { self.reopen_chat(schedule) }
        })
    }

    /// Archives the workspace, whose chats have no agent running.
    pub(crate) fn archives(&self, workspace: &str) -> Judged {
        let id = WorkspaceId::from(workspace);
        self.advance_workspace(&id, Input::ArchiveAnyway, None).unwrap().expect("it was ready");
        let mut told = self.advances(&id, Evidence::AdmissionClosed);
        for chat in self.chats_to_stop(&id).unwrap() {
            told.extend(self.plays(chat.as_str(), |schedule| self.stop_for_archive(schedule, false)).told);
        }
        let rest = [
            Evidence::Drained,
            Evidence::ScriptEnded { succeeded: true },
            Evidence::Verified,
            Evidence::RemovalConfirmed,
        ];
        for evidence in rest {
            told.extend(self.advances(&id, evidence));
        }
        told
    }

    /// What came of the workspace's current step.
    pub(crate) fn advances(&self, workspace: &WorkspaceId, evidence: Evidence) -> Judged {
        let action = self.lifecycle(workspace).unwrap().action().expect("it's moving");
        self.advance_workspace(workspace, Input::Observed(action, evidence), None).unwrap().expect("it moved on").news
    }

    /// Runs the workspace's setup, which exits with `code`.
    pub(crate) fn sets_up(&self, workspace: &WorkspaceId, code: i32) {
        let started = self.advance_workspace(workspace, Input::StartSetup, None).unwrap().expect("it was ready");
        let attempt = started.view.setup_attempt().expect("it's running");
        self.advance_workspace(workspace, Input::SetupEnded(attempt, Some(code)), None).unwrap();
    }

    /// Each prompt a follow has sent the chat, oldest first.
    pub(crate) fn news_in(&self, chat: &str) -> Vec<Submission> {
        let log = self.read_events(&chat.into(), Seq::FIRST, 1000, u64::MAX, false).unwrap();
        let news = log.into_iter().filter_map(|event| {
            let EventBody::UserPrompt { client_msg_id: Some(id), prompt, from } = event.body else {
                return None;
            };
            let files = prompt.files.iter().map(|file| file.id.clone()).collect();
            matches!(from, PromptFrom::Follow { .. })
                .then(|| Submission::new(id, prompt.with_files(files), from, Timing::Now))
        });
        news.collect()
    }
}

pub(crate) fn turn_ended(outcome: TurnOutcome) -> WorkerEvent {
    turn_result(1, outcome)
}

pub(crate) fn turn_result(number: u64, outcome: TurnOutcome) -> WorkerEvent {
    let end = TurnEnd {
        outcome,
        errors: Vec::new(),
        result: None,
        duration_ms: None,
        cost_usd: None,
        num_turns: None,
        models: Vec::new(),
        tokens: None,
        only_compacted: false,
        request_failed: false,
    };
    WorkerEvent::TurnEnded { turn: TurnId { run: RunId::new(1), number }, end: Box::new(end) }
}
