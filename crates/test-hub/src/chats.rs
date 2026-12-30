use hub::WorkerLinkV7;
use hub::scheduling::SchedulerHandle;
use hub::store::ChatSeed;
use protocol::capability::output::TodoList;
use protocol::client::chat_controls::ChatControlsClient;
use protocol::client::chat_drafts::ChatDraftsClient;
use protocol::client::chat_lists::ChatRow;
use protocol::client::chats::ChatsClient;
use protocol::event::{ChatEvent, EventBody};
use protocol::fixtures::observed;
use protocol::model::{
    CacheTtl, ChatId, ContextUsage, ConversationCache, Ending, MessageId, ModelName, Observation, ObservationKey,
    Observed, Place, PromptCache, Proposal, ProposalId, RunId, Seq, SettledBy, SubagentId, WorkspaceId,
};
use protocol::tail::Tail;
use protocol::worker::executions::{AgentRun, Execution, WorkerEvent};
use test_worker::{ScriptedExecutions, scripted_capabilities};
use tokio::sync::watch;

use crate::builder::{MINUTE_MS, NOW_MS};
use crate::harness::TestHub;
use crate::runtime;

const MAX_READ_EVENTS: u32 = 10_000;
const MAX_READ_BYTES: u64 = 64 * 1024 * 1024;

#[expect(clippy::unwrap_used, reason = "in-memory test harness panics loudly on synthetic fixture failures")]
impl TestHub {
    pub fn chats(&self, workspace: &WorkspaceId) -> Vec<ChatRow> {
        let api = self.client::<ChatsClient>();
        runtime::block_on(api.list(workspace.clone()).snapshot()).unwrap().chats
    }

    pub fn chat_row(&self, id: &ChatId) -> (WorkspaceId, ChatRow) {
        let workspace = self.meta(id).workspace_id;
        let row = self.chats(&workspace).into_iter().find(|row| &row.id == id).unwrap();
        (workspace, row)
    }

    pub fn save_decision(
        &self,
        chat: &ChatId,
        approval: &protocol::model::ApprovalId,
        draft: Option<protocol::model::DecisionDraft>,
    ) {
        let api = self.client::<ChatDraftsClient>();
        runtime::block_on(async {
            api.save_decision(chat.clone(), client_core::new_request_id(), approval.clone(), draft).await
        })
        .unwrap()
        .unwrap();
    }

    /// The chat [`TestHub::chat`] made last.
    pub fn last_chat_id(&self) -> Option<ChatId> {
        self.chosen.last_chat()
    }

    pub fn proposal(&self, id: &ProposalId) -> Option<Proposal> {
        self.hub.store().get_proposal(id).ok()
    }

    /// Has the hub hear over `link` that the chat's agent is on `run`, for a worker the test runs itself, which has
    /// none.
    pub async fn runs_over(&self, link: &WorkerLinkV7, id: &ChatId, run: RunId) -> SchedulerHandle {
        let executions = ScriptedExecutions::default();
        let api = self.client::<ChatControlsClient>();
        let chat = api.state(id.clone()).snapshot().await.unwrap();
        let run = AgentRun {
            id: run,
            selection: chat.agent.selection,
            capabilities: Some(scripted_capabilities()),
            mode: chat.agent.mode,
            interaction: chat.interaction.mode(),
            pid: None,
        };
        let idle = Execution { run: Some(run), ..Execution::without_an_agent() };
        executions.publish(id, WorkerEvent::ExecutionChanged(Box::new(idle)));
        let connection = executions.connect();
        let chat = self.hub.speak_for_chat(id, link, connection.client()).await.unwrap();
        waiting::task::for_signal("the hub to hear what a chat runs", executions.recorded()).await;
        waiting::task::for_signal("a chat to catch up", async {
            let mut watch = api.state(id.clone()).watch().await.unwrap();
            if watch.initial.activity.stale {
                loop {
                    if let rrpc::Update::Value(controls) | rrpc::Update::Replace(controls) = watch.next().await.unwrap()
                        && !controls.activity.stale
                    {
                        break;
                    }
                }
            }
        })
        .await;
        self.keep_alive((executions, connection));
        chat
    }

    /// Has the chat's agent be partway through writing `tail`.
    pub fn set_tail(&self, id: &ChatId, tail: Tail) {
        let (reading, closed) = watch::channel(false);
        runtime::block_on(self.hub.seed_tail(id, tail, closed)).unwrap();
        self.keep_alive(reading);
    }

    pub fn working_for(&self, id: &ChatId, so_far_ms: i64) {
        let chat = self.controls(id);
        assert!(chat.activity.turn.is_some(), "only a running chat has a turn going");
        self.seed(id, ChatSeed::Started(Some(NOW_MS - so_far_ms)));
        self.worked_in(&chat.workspace_id, NOW_MS - so_far_ms);
    }

    pub fn last_turn_took(&self, id: &ChatId, took_ms: i64) {
        let events = self.events_from(id, Seq::default());
        let mut ended = events.into_iter().last().unwrap();
        let EventBody::TurnEnded { started_at_ms, .. } = &mut ended.body else {
            panic!("the log ends mid-turn");
        };
        let started = ended.ts_ms - took_ms;
        *started_at_ms = Some(started);
        self.rewrite_event(id, &ended);
        self.seed(id, ChatSeed::Started(Some(started)));
        self.worked_in(&self.meta(id).workspace_id, started);
    }

    /// Has the last chat's last turn run from 11:57 PM to 12:04 AM the night before [`NOW_MS`].
    pub fn last_turn_past_midnight(&self) {
        let id = self.last_chat_id().unwrap();
        let midnight_ms = NOW_MS - 15 * 60 * MINUTE_MS;
        let started_ms = midnight_ms - 3 * MINUTE_MS;
        let events = self.events_from(&id, Seq::default());
        let mut ended = events.into_iter().last().unwrap();
        let EventBody::TurnEnded { started_at_ms, .. } = &mut ended.body else {
            panic!("the log ends mid-turn");
        };
        *started_at_ms = Some(started_ms);
        ended.ts_ms = midnight_ms + 4 * MINUTE_MS;
        self.rewrite_event(&id, &ended);
        self.seed(&id, ChatSeed::Started(Some(started_ms)));
        self.worked_in(&self.meta(&id).workspace_id, started_ms);
    }

    /// Has `id`'s last turn end `minutes_before_now` minutes before [`NOW_MS`], three seconds after a 1h cache hit.
    pub fn cached(&self, id: &ChatId, minutes_before_now: i64) {
        let used_at_ms = NOW_MS - minutes_before_now * MINUTE_MS;
        let events = self.events_from(id, Seq::default());
        let mut ended = events.into_iter().last().unwrap();
        let EventBody::TurnEnded { started_at_ms, .. } = &mut ended.body else {
            panic!("the log ends mid-turn");
        };
        let moved_ms = used_at_ms + 3_000 - ended.ts_ms;
        *started_at_ms = started_at_ms.map(|at| at + moved_ms);
        ended.ts_ms += moved_ms;
        let started = *started_at_ms;
        self.rewrite_event(id, &ended);
        if let Some(at) = started {
            self.seed(id, ChatSeed::Started(Some(at)));
        }
        self.read_reply(id);
        let context = self.context_said(id).unwrap_or_else(|| {
            let context = ContextUsage {
                used_tokens: 313_500,
                max_tokens: 500_000,
                model_tokens: None,
                max_set_by: None,
                parts: Vec::new(),
            };
            self.say_context(id, context.clone());
            context
        });
        let model = Some(ModelName::named("claude-opus-5-5"));
        let held = PromptCache { used_at_ms, ttl: CacheTtl::OneHour, model, tokens: context.used_tokens };
        self.observe(observed::cache(id.clone(), ConversationCache::worked_out(Some(held), Some(&context))));
    }

    pub fn say_context(&self, id: &ChatId, context: ContextUsage) {
        let held = match self.observed(&ObservationKey::ChatCache { chat_id: id.clone() }) {
            Some(Observation::ChatCache {
                cache: Observed::AsOf { value, .. } | Observed::Current { value }, ..
            }) => value.held,
            _ => None,
        };
        self.observe(observed::cache(id.clone(), ConversationCache::worked_out(held, Some(&context))));
        self.observe(observed::context(id.clone(), context));
    }

    pub fn say_todos(&self, id: &ChatId, todos: TodoList) {
        self.observe(observed::todos(id.clone(), todos));
    }

    pub fn idle_before(&self, id: &ChatId, seq: Seq, idle_ms: i64) {
        for mut event in self.events_from(id, Seq::default()) {
            if let EventBody::RequestFailed { tries, .. } = &mut event.body {
                for one in tries.iter_mut().filter(|one| one.from < seq) {
                    one.at_ms -= idle_ms;
                }
            } else if event.seq >= seq {
                continue;
            }
            if event.seq < seq {
                event.ts_ms -= idle_ms;
            }
            if let EventBody::TurnEnded { started_at_ms, .. } = &mut event.body {
                *started_at_ms = started_at_ms.map(|at| at - idle_ms);
            }
            self.rewrite_event(id, &event);
        }
        self.seed(id, ChatSeed::Earlier(idle_ms));
    }

    pub fn read_reply(&self, id: &ChatId) {
        self.hub.store().mark_read(id, self.meta(id).reading.reply_seq).unwrap();
    }

    pub fn unread(&self, id: &ChatId) {
        self.hub.store().mark_unread(id).unwrap();
    }

    pub fn close(&self, id: &ChatId, minutes_before_now: i64) {
        self.seed(id, ChatSeed::Closed(NOW_MS - minutes_before_now * MINUTE_MS));
    }

    pub fn keep_reply_heard(&self, id: &ChatId, message: &MessageId, ending: Ending, settled_by: SettledBy) {
        runtime::block_on(self.hub.seed_reply_heard(id, message, ending, settled_by)).unwrap();
    }

    pub fn events_from(&self, id: &ChatId, from_seq: Seq) -> Vec<ChatEvent> {
        self.hub.store().read_events(id, from_seq, MAX_READ_EVENTS, MAX_READ_BYTES, false).unwrap_or_default()
    }

    pub fn placed_from(&self, id: &ChatId, subagent: Option<&SubagentId>, from: Place) -> Vec<ChatEvent> {
        self.events_from(id, Seq::default())
            .into_iter()
            .filter(|event| event.subagent.as_ref() == subagent && event.place >= from)
            .collect()
    }

    fn rewrite_event(&self, id: &ChatId, event: &ChatEvent) {
        runtime::block_on(self.hub.seed_event_update(id, event.seq, event.ts_ms, &event.body)).unwrap();
    }

    fn worked_in(&self, workspace: &WorkspaceId, at_ms: i64) {
        let current = self.hub.store().get_workspace(workspace).ok().and_then(|w| w.user_active_at_ms);
        let next = current.max(Some(at_ms));
        runtime::block_on(self.hub.seed_activity(workspace, next)).unwrap();
    }

    fn context_said(&self, id: &ChatId) -> Option<ContextUsage> {
        match self.observed(&ObservationKey::ChatContext { chat_id: id.clone() }) {
            Some(Observation::ChatContext {
                context: Observed::AsOf { value, .. } | Observed::Current { value },
                ..
            }) => Some(value),
            _ => None,
        }
    }
}
