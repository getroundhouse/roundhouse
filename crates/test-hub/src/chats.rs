use hub::WorkerLinkV7;
use hub::scheduling::SessionHandle;
use hub::store::{StoredSession, execution_of};
use protocol::capability::output::TodoList;
use protocol::event::{EventBody, SessionEvent};
use protocol::fixtures::observed;
use protocol::model::{
    CacheTtl, ContextUsage, ConversationCache, Ending, MessageId, ModelName, Observation, ObservationKey, Observed,
    Place, PromptCache, Proposal, ProposalId, RunId, Seq, Session, SessionId, SessionStatus, SettledBy, SubagentId,
    Title, WorkspaceId,
};
use protocol::prompt::{ModelSelection, Prompt};
use protocol::tail::Tail;
use protocol::worker::sessions::{AgentRun, Execution, WorkerEvent};
use test_worker::{ScriptedSessions, scripted_capabilities};
use tokio::sync::watch;

use crate::builder::{EVENT_GAP_MS, MINUTE_MS, NOW_MS};
use crate::harness::TestHub;
use crate::runtime;

const MAX_READ_EVENTS: u32 = 10_000;
const MAX_READ_BYTES: u64 = 64 * 1024 * 1024;

#[expect(clippy::unwrap_used, reason = "in-memory test harness panics loudly on synthetic fixture failures")]
impl TestHub {
    /// Creates a chat session in `workspace` with `events` in it, and has it be the last thing done in the workspace.
    pub fn chat(&self, workspace: &WorkspaceId, status: SessionStatus, events: Vec<EventBody>) -> SessionId {
        let id = self.chosen.chat();
        let created_at_ms = self.chosen.time();
        let title = events.iter().find_map(|body| {
            let EventBody::UserPrompt { prompt: Prompt { text, .. }, .. } = body else { return None };
            Title::from_first_line(text)
        });
        let mut session = Session {
            workspace_id: workspace.clone(),
            status,
            created_at_ms,
            updated_at_ms: created_at_ms,
            title,
            agent_opened: Some(!events.is_empty()),
            ..protocol::fixtures::session(id.as_str())
        };
        // As the events leave them, since the worker says so before the hub reads any.
        let tasks = events.iter().rev().find_map(|body| {
            let EventBody::AgentTasks { tasks, .. } = body else { return None };
            Some(tasks.clone())
        });
        session.background_tasks = tasks.unwrap_or_default();
        session.composer = Some(Box::new(protocol::prompt::ComposerSelection {
            selection: ModelSelection::execution(&session),
            origin: protocol::prompt::SelectionOrigin::Unknown,
        }));
        let ws_before = self.hub.store().get_workspace(workspace).ok().and_then(|w| w.user_active_at_ms);
        let stored = StoredSession { session, agent_session_id: None };
        let pairs: Vec<_> = events
            .into_iter()
            .enumerate()
            .map(|(idx, body)| (created_at_ms + EVENT_GAP_MS * i64::try_from(idx + 1).unwrap(), body))
            .collect();
        let ws_active = ws_before.max(Some(created_at_ms));
        let says = execution_of(&stored.session);
        if let Some(runs) = &says {
            self.worker_speaks_for(&stored.session, runs);
        }
        let seeded = runtime::block_on(self.hub.seed_chat(&stored, &pairs, ws_active)).unwrap();
        if says.is_some() {
            self.once_the_hub_has_heard(&stored.session);
        }
        // An attachment is kept only with a chat that's there, so its bytes follow the chat being told of.
        self.sync_event_attachments(&id, &seeded);
        id
    }

    /// The chat [`TestHub::chat`] made last.
    pub fn last_session_id(&self) -> Option<SessionId> {
        self.chosen.last_chat()
    }

    pub fn session(&self, id: &SessionId) -> Option<Session> {
        self.hub.store().get_session(id).ok().map(|s| s.session)
    }

    /// `workspace`'s chats, oldest first.
    pub fn sessions(&self, workspace: &WorkspaceId) -> Vec<Session> {
        self.hub.store().list_sessions(workspace).unwrap()
    }

    pub fn proposal(&self, id: &ProposalId) -> Option<Proposal> {
        self.hub.store().get_proposal(id).ok()
    }

    /// Writes `id`'s record as `edit` leaves it, has its worker say the same, and starts each wait it adds.
    pub fn update_session(&self, id: &SessionId, edit: impl FnOnce(&mut Session)) -> Session {
        let before = self.hub.store().get_session(id).unwrap().session;
        let mut session = before.clone();
        edit(&mut session);
        // Fixture edits that describe an agent also supply its initial picker choice.
        if session.composer == before.composer && before.composer_selection() == ModelSelection::execution(&before) {
            let selection = ModelSelection::execution(&session);
            if let Some(composer) = &mut session.composer {
                composer.selection = selection;
            }
        }
        self.sync_session_attachments(&session);
        let (said, says) = (execution_of(&before), execution_of(&session));
        let changed = (says != said).then(|| says.unwrap_or_else(Execution::without_an_agent));
        if let Some(runs) = &changed {
            self.worker_speaks_for(&session, runs);
        }
        let updated = runtime::block_on(self.hub.seed_session_update(&session)).unwrap();
        if let Some(runs) = &changed {
            // Hearing it before the seed, a chat that's connected would log what changed.
            self.worker_says(&session, runs);
            self.once_the_hub_has_heard(&session);
        }
        let waits_added: Vec<_> =
            session.follows.iter().filter(|wait| !before.follows.iter().any(|w| w.id == wait.id)).collect();
        if waits_added.is_empty() {
            return updated;
        }
        for wait in waits_added {
            self.add_wait(wait);
        }
        self.session(id).unwrap()
    }

    /// Has the chat's worker speak for it before the hub is seeded, since the chat would take anything else the worker
    /// said for the truth. It agrees to whatever it's asked, and never answers a prompt.
    fn worker_speaks_for(&self, session: &Session, runs: &Execution) {
        // One that starts later would have lost this, and mean the chat's agent has gone.
        let worker = self.connected_worker(&session.workspace_id);
        if worker.sessions().speaks_for(&session.id) {
            return;
        }
        worker.sessions().agree_to_all();
        self.worker_says(session, runs);
        runtime::block_on(async {
            // The worker would wait as it stops for whatever the chat left unread there.
            waiting::task::for_signal("the hub to hear the agents", worker.agents_recorded()).await;
            self.hub.let_go_to_seed(&session.id).await.unwrap();
        });
    }

    fn worker_says(&self, session: &Session, runs: &Execution) {
        let runs = Box::new(runs.clone());
        self.worker(&session.workspace_id).sessions().publish(&session.id, WorkerEvent::ExecutionChanged(runs));
    }

    fn once_the_hub_has_heard(&self, session: &Session) {
        let worker = self.worker(&session.workspace_id);
        runtime::block_on(async {
            waiting::task::for_signal("a chat to connect", self.hub.connect_seeded_chat(&session.id)).await.unwrap();
            waiting::task::for_signal("the hub to hear what a chat runs", worker.sessions().recorded()).await;
        });
    }

    /// Has the hub hear over `link` that the chat's agent is on `run`, for a worker the test runs itself, which has
    /// none.
    pub async fn runs_over(&self, link: &WorkerLinkV7, id: &SessionId, run: RunId) -> SessionHandle {
        let (sessions, chat) = (ScriptedSessions::default(), self.session(id).unwrap());
        let run = AgentRun {
            id: run,
            selection: ModelSelection::execution(&chat),
            capabilities: Some(scripted_capabilities()),
            mode: chat.mode,
            interaction: chat.interaction.mode(),
            pid: None,
        };
        let idle = Execution { run: Some(run), ..Execution::without_an_agent() };
        sessions.publish(id, WorkerEvent::ExecutionChanged(Box::new(idle)));
        let connection = sessions.connect();
        let chat = self.hub.speak_for_chat(id, link, connection.client()).await.unwrap();
        waiting::task::for_signal("the hub to hear what a chat runs", sessions.recorded()).await;
        waiting::task::for_signal("a chat to catch up", chat.view().wait_for(|view| !view.stale)).await.unwrap();
        self.keep_alive((sessions, connection));
        chat
    }

    /// Has the chat's agent be partway through writing `tail`.
    pub fn set_tail(&self, id: &SessionId, tail: Tail) {
        let (reading, closed) = watch::channel(false);
        runtime::block_on(self.hub.seed_tail(id, tail, closed)).unwrap();
        self.keep_alive(reading);
    }

    pub fn working_for(&self, id: &SessionId, so_far_ms: i64) {
        let session = self.update_session(id, |session| {
            assert_eq!(session.status, SessionStatus::Running, "only a running chat has a turn going");
            session.turn_started_at_ms = Some(NOW_MS - so_far_ms);
        });
        self.worked_in(&session.workspace_id, NOW_MS - so_far_ms);
    }

    pub fn last_turn_took(&self, id: &SessionId, took_ms: i64) {
        let events = self.events_from(id, Seq::default());
        let mut ended = events.into_iter().last().unwrap();
        let EventBody::TurnEnded { started_at_ms, .. } = &mut ended.body else {
            panic!("the log ends mid-turn");
        };
        let started = ended.ts_ms - took_ms;
        *started_at_ms = Some(started);
        self.rewrite_event(id, &ended);
        let session = self.update_session(id, |s| s.turn_started_at_ms = Some(started));
        self.worked_in(&session.workspace_id, started);
    }

    /// Has the last chat's last turn run from 11:57 PM to 12:04 AM the night before [`NOW_MS`].
    pub fn last_turn_past_midnight(&self) {
        let id = self.last_session_id().unwrap();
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
        let session = self.update_session(&id, |s| s.turn_started_at_ms = Some(started_ms));
        self.worked_in(&session.workspace_id, started_ms);
    }

    /// Has `id`'s last turn end `minutes_before_now` minutes before [`NOW_MS`], three seconds after a 1h cache hit.
    pub fn cached(&self, id: &SessionId, minutes_before_now: i64) {
        let used_at_ms = NOW_MS - minutes_before_now * MINUTE_MS;
        let events = self.events_from(id, Seq::default());
        let mut ended = events.into_iter().last().unwrap();
        let EventBody::TurnEnded { started_at_ms, .. } = &mut ended.body else {
            panic!("the log ends mid-turn");
        };
        let moved_ms = used_at_ms + 3_000 - ended.ts_ms;
        *started_at_ms = started_at_ms.map(|at| at + moved_ms);
        ended.ts_ms += moved_ms;
        let reply = ended.seq;
        self.rewrite_event(id, &ended);
        self.update_session(id, |s| {
            s.turn_started_at_ms = s.turn_started_at_ms.map(|at| at + moved_ms);
            (s.reply_seq, s.read_seq) = (reply, reply);
        });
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

    pub fn say_context(&self, id: &SessionId, context: ContextUsage) {
        let held = match self.observed(&ObservationKey::SessionCache { session_id: id.clone() }) {
            Some(Observation::SessionCache {
                cache: Observed::AsOf { value, .. } | Observed::Current { value },
                ..
            }) => value.held,
            _ => None,
        };
        self.observe(observed::cache(id.clone(), ConversationCache::worked_out(held, Some(&context))));
        self.observe(observed::context(id.clone(), context));
    }

    pub fn say_todos(&self, id: &SessionId, todos: TodoList) {
        self.observe(observed::todos(id.clone(), todos));
    }

    pub fn idle_before(&self, id: &SessionId, seq: Seq, idle_ms: i64) {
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
        self.update_session(id, |s| s.created_at_ms -= idle_ms);
    }

    pub fn read_reply(&self, id: &SessionId) {
        self.update_session(id, |session| {
            assert!(session.last_seq > Seq::default(), "a chat with nothing in it has no reply");
            (session.reply_seq, session.read_seq) = (session.last_seq, session.last_seq);
        });
    }

    pub fn unread(&self, id: &SessionId) {
        self.update_session(id, |session| {
            assert!(session.last_seq > Seq::default(), "a chat with nothing in it has no reply");
            (session.reply_seq, session.read_seq) = (session.last_seq, Seq::default());
        });
    }

    pub fn close(&self, id: &SessionId, minutes_before_now: i64) {
        self.update_session(id, |s| s.closed_at_ms = Some(NOW_MS - minutes_before_now * MINUTE_MS));
    }

    pub fn keep_reply_heard(&self, id: &SessionId, message: &MessageId, ending: Ending, settled_by: SettledBy) {
        runtime::block_on(self.hub.seed_reply_heard(id, message, ending, settled_by)).unwrap();
    }

    pub fn events_from(&self, id: &SessionId, from_seq: Seq) -> Vec<SessionEvent> {
        self.hub.store().read_events(id, from_seq, MAX_READ_EVENTS, MAX_READ_BYTES, false).unwrap_or_default()
    }

    pub fn placed_from(&self, id: &SessionId, subagent: Option<&SubagentId>, from: Place) -> Vec<SessionEvent> {
        self.events_from(id, Seq::default())
            .into_iter()
            .filter(|event| event.subagent.as_ref() == subagent && event.place >= from)
            .collect()
    }

    fn rewrite_event(&self, id: &SessionId, event: &SessionEvent) {
        runtime::block_on(self.hub.seed_event_update(id, event.seq, event.ts_ms, &event.body)).unwrap();
    }

    fn worked_in(&self, workspace: &WorkspaceId, at_ms: i64) {
        let current = self.hub.store().get_workspace(workspace).ok().and_then(|w| w.user_active_at_ms);
        let next = current.max(Some(at_ms));
        runtime::block_on(self.hub.seed_activity(workspace, next)).unwrap();
    }

    fn context_said(&self, id: &SessionId) -> Option<ContextUsage> {
        match self.observed(&ObservationKey::SessionContext { session_id: id.clone() }) {
            Some(Observation::SessionContext {
                context: Observed::AsOf { value, .. } | Observed::Current { value },
                ..
            }) => Some(value),
            _ => None,
        }
    }
}
