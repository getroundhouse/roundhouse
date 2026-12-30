use hub::store::ChatSeed;
use protocol::client::chat_controls::{ChatAgent, ChatControlState};
use protocol::client::chat_drafts::ChatDraftsClient;
use protocol::event::{AgentTask, EventBody};
use protocol::model::{ChatId, DraftToKeep, Interaction, QueuedPrompt, RunId, StartedBy, Title, WorkspaceId};
use protocol::worker::executions::{
    AgentRun, ControlOutcome, ControlRequest, EndRunOutcome, Execution, Foreground, Input, RunExit, StopRequest,
    WorkerEvent,
};

use crate::builder::{EVENT_GAP_MS, NOW_MS};
use crate::{ExecutionCommand, TestHub, runtime};

/// Where to pick up after the history. Tasks and outstanding approvals come from the events.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    Idle,
    Working,
    Interrupted,
}

#[expect(clippy::unwrap_used, reason = "invalid history must fail its test")]
impl TestHub {
    pub fn chat(&self, workspace: &WorkspaceId, turn: Turn, events: Vec<EventBody>) -> ChatId {
        let id = self.chosen.chat();
        let at = self.chosen.time();
        let pairs: Vec<_> = events
            .into_iter()
            .enumerate()
            .map(|(n, body)| (at + EVENT_GAP_MS * i64::try_from(n + 1).unwrap(), body))
            .collect();
        let store = self.hub.store();
        let history = store.seed_history(workspace, &id, at, &pairs, turn == Turn::Interrupted).unwrap();
        self.sync_event_attachments(&id, &history);
        let tasks = pairs
            .into_iter()
            .rev()
            .find_map(|(_, body)| {
                let EventBody::AgentTasks { tasks, .. } = body else { return None };
                Some(tasks)
            })
            .unwrap_or_default();
        if turn == Turn::Working || !tasks.is_empty() {
            self.report(&self.controls(&id), turn == Turn::Working, tasks);
            if turn == Turn::Working {
                // The worker joined mid-turn. Only working_for knows when it started.
                self.seed(&id, ChatSeed::Started(None));
            }
        }
        id
    }

    pub(crate) fn seed(&self, id: &ChatId, change: ChatSeed) {
        runtime::block_on(self.hub.seed_chat_change(id, change)).unwrap();
    }

    pub fn set_title(&self, id: &ChatId, title: Option<Title>) {
        self.seed(id, ChatSeed::Title(title));
    }

    pub fn set_started_by(&self, id: &ChatId, by: StartedBy) {
        self.seed(id, ChatSeed::StartedBy(by));
    }

    pub fn set_agent(&self, id: &ChatId, edit: impl FnOnce(&mut ChatAgent)) {
        let mut chat = self.controls(id);
        let had_claims = chat.agent.capabilities.is_some();
        edit(&mut chat.agent);
        self.seed(id, ChatSeed::Agent(Box::new(chat.agent.clone())));
        let working = chat.activity.turn.is_some();
        if working || had_claims || chat.agent.capabilities.is_some() || chat.activity.has_tasks {
            self.report(&chat, working, self.background(id).tasks);
        }
    }

    pub fn set_interaction(&self, id: &ChatId, interaction: Interaction) {
        self.seed(id, ChatSeed::Interaction(interaction));
    }

    pub fn set_queue(&self, id: &ChatId, prompts: Vec<QueuedPrompt>, held: bool) {
        for file in prompts.iter().flat_map(|prompt| &prompt.prompt.files) {
            let bytes = self.attachment_bytes.lock().get(&file.id).cloned();
            if let Some(bytes) = bytes {
                self.attachments().add_to_chat(id, file, bytes);
            }
        }
        self.seed(id, ChatSeed::Queue { prompts, held });
    }

    pub fn set_draft(&self, id: &ChatId, draft: DraftToKeep) {
        let api = self.client::<ChatDraftsClient>();
        runtime::block_on(async { api.save_composer(id.clone(), client_core::new_request_id(), draft, NOW_MS).await })
            .unwrap()
            .unwrap();
    }

    pub fn working(&self, id: &ChatId) {
        self.report(&self.controls(id), true, self.background(id).tasks);
    }

    pub fn idle(&self, id: &ChatId) {
        self.report(&self.controls(id), false, self.background(id).tasks);
    }

    pub fn set_tasks(&self, id: &ChatId, tasks: Vec<AgentTask>) {
        let chat = self.controls(id);
        self.report(&chat, chat.activity.turn.is_some(), tasks);
    }

    /// Answer the next control on a manually driven worker. Scripted turns answer their own controls.
    pub fn complete_control(&self, id: &ChatId) {
        let worker = self.worker(&self.meta(id).workspace_id);
        let feed = worker.executions();
        runtime::block_on(async {
            let asked = waiting::task::for_signal("the control to reach the worker", feed.commanded()).await;
            assert_eq!(&asked.chat, id);
            let ExecutionCommand::Control(request) = asked.command else { panic!("expected a control") };
            let ControlRequest { id: command, run, control, without_secrets, .. } = *request;
            let done = WorkerEvent::ControlCompleted {
                id: command,
                run,
                control: without_secrets.or(control),
                outcome: ControlOutcome::Done,
            };
            feed.publish(id, done);
            waiting::task::for_signal("the hub to record the control result", feed.recorded()).await;
        });
    }

    /// The requested run exits before the worker confirms Stop or a restart.
    pub fn complete_stop(&self, id: &ChatId) {
        let chat = self.controls(id);
        let running = chat.activity.turn.map(|turn| turn.run).or_else(|| self.chat_row(id).1.run);
        let worker = self.worker(&chat.workspace_id);
        let feed = worker.executions();
        runtime::block_on(async {
            let asked = waiting::task::for_signal("Stop to reach the worker", feed.commanded()).await;
            assert_eq!(&asked.chat, id);
            let ExecutionCommand::Stop(stop) = asked.command else { panic!("expected a stop") };
            let run = match stop {
                StopRequest::Work => running.unwrap(),
                StopRequest::End(run) | StopRequest::IfIdle(run) => run,
            };
            let exit = WorkerEvent::RunExited {
                run,
                requested: true,
                during_a_turn: chat.activity.turn.is_some(),
                exit: RunExit::default(),
            };
            feed.publish(id, exit);
            feed.publish(id, WorkerEvent::ExecutionChanged(Box::new(Execution::without_an_agent())));
            let done = match stop {
                StopRequest::Work => WorkerEvent::Stopped,
                StopRequest::End(run) | StopRequest::IfIdle(run) => {
                    WorkerEvent::EndRunCompleted { run, outcome: EndRunOutcome::Gone }
                }
            };
            feed.publish(id, done);
            waiting::task::for_signal("the hub to record the stop", feed.recorded()).await;
        });
    }

    /// Publish before attaching so the worker chooses the manual feed on its first read.
    fn report(&self, chat: &ChatControlState, working: bool, tasks: Vec<AgentTask>) {
        let worker = self.connected_worker(&chat.workspace_id);
        let feed = worker.executions();
        let first = !feed.speaks_for(&chat.id);
        let execution = self.execution(chat, working, tasks);
        feed.publish(&chat.id, WorkerEvent::ExecutionChanged(Box::new(execution)));
        runtime::block_on(async {
            if first {
                waiting::task::for_signal("previous agent reports", worker.agents_recorded()).await;
            }
            let _chat = self.hub.connect_seeded_chat(&chat.id, first).await.unwrap();
            waiting::task::for_signal("the worker's execution report", feed.recorded()).await;
        });
    }

    fn execution(&self, chat: &ChatControlState, working: bool, tasks: Vec<AgentTask>) -> Execution {
        let known = chat.agent.capabilities.as_ref();
        if known.is_none() && !working && tasks.is_empty() {
            return Execution::without_an_agent();
        }
        let run = AgentRun {
            id: known.map_or_else(|| RunId::new(1), |known| known.run),
            selection: chat.agent.selection.clone(),
            capabilities: known.map(|known| (*known.claims).clone()),
            mode: chat.agent.mode,
            interaction: chat.interaction.mode(),
            pid: None,
        };
        let turn = chat.activity.turn.map_or(1, |turn| turn.number);
        let (foreground, input) = if !working {
            (Foreground::Idle, Input::Ready)
        } else if self.open_approvals(&chat.id).is_empty() {
            (Foreground::Running { turn }, Input::Ready)
        } else {
            (Foreground::WaitingApproval { turn }, Input::Unavailable)
        };
        Execution { run: Some(run), foreground, input, tasks }
    }
}
