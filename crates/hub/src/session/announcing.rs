use std::sync::Arc;

use protocol::capability::Report;
use protocol::client::HubNotice;
use protocol::event::titles::Outcome;
use protocol::event::{CompactionOutcome, EventBody, TurnOutcome};
use protocol::model::{RecordKey, RunId, Session, SubagentId};
use tracing::{Instrument as _, error};

use super::cache::{ChatCache, context_changed};
use super::diagnostics::{log_diagnostic, log_plan_launch};
use super::limits::{ReportedRun, RunAccount};
use crate::hub::{Hub, Keeper, LimitsTold, SessionContext, SessionGoal, SessionKey, SessionTodos, SessionToolServers};
use crate::spans;
use crate::store::{Appended, Committed, QuestionChange};
use crate::worker_link::WorkerLinkId;

/// Tells clients what a chat's task committed. The task waits for it, so everything is told in the order it was
/// committed. It never waits for another chat's task, which could be waiting for this one.
pub(crate) struct Announcer {
    chat: SessionKey,
    /// As it was last told, or as the hub read it on opening the chat.
    told: Session,
    /// Read the first time it's wanted, from what the hub last told of it.
    cache: Option<ChatCache>,
    account: RunAccount,
}

impl Announcer {
    pub(crate) fn new(session: Session) -> Self {
        let chat = SessionKey { workspace_id: session.workspace_id.clone(), session_id: session.id.clone() };
        Self { chat, told: session, cache: None, account: RunAccount::default() }
    }

    pub(crate) fn chat(&self) -> &SessionKey {
        &self.chat
    }

    pub(crate) async fn committed(&mut self, hub: &Arc<Hub>, committed: Committed, link: Option<WorkerLinkId>) {
        let Committed { mut events, told: elsewhere, acted, account, replies, reports, archive, .. } = committed;
        for event in &events {
            log_diagnostic(&event.event, self.told.agent);
        }
        self.settle_observations(hub, &events).await;
        self.tell_session(hub).await;
        self.check_titles(hub, &events);
        self.runs_started(hub, &events, link).await;
        if acted || events.iter().any(|event| {
            event.by_the_person
                || matches!(&event.event.body, EventBody::WorkspaceTitleChecked(result) if result.check.outcome == Outcome::Changed)
                || matches!(&event.event.body, EventBody::ChatTitleChecked(result) if result.workspace_named)
        }) {
            hub.announce_workspace(&self.chat.workspace_id).await;
        }
        for account in events.iter_mut().filter_map(|event| event.account.take()).chain(account) {
            hub.notify(HubNotice::Account(account));
        }
        for change in events.iter_mut().filter_map(|event| event.question.take()) {
            hub.notify(self.question(change));
        }
        for reply in replies {
            hub.notify(HubNotice::ReplyHeard(reply));
        }
        self.tell_subagents(hub, events).await;
        for (run, report) in reports {
            self.reported(hub, run, report, link).await;
        }
        hub.follow_up(elsewhere);
        if let Some(archive) = archive {
            hub.archive_after_turn(self.chat.session_id.clone(), archive);
        }
    }

    fn check_titles(&self, hub: &Arc<Hub>, events: &[Appended]) {
        for event in events.iter().map(|a| &a.event) {
            if event.subagent.is_none()
                && matches!(
                    event.body,
                    EventBody::TurnEnded {
                        outcome: TurnOutcome::Success,
                        request_failed: false,
                        only_compacted: false,
                        ..
                    }
                )
            {
                let agent = event.answered_by.unwrap_or(self.told.agent);
                hub.turn_to_title(&self.told, agent, event.seq, event.run);
            }
            if let EventBody::ChatTitleChecked(result) = &event.body
                && result.check.outcome == Outcome::Changed
                && !result.workspace_named
            {
                hub.chat_title_changed(&self.told, result.previous_title.clone());
            }
        }
    }

    /// What the agent said of itself that no longer holds.
    async fn settle_observations(&mut self, hub: &Hub, events: &[Appended]) {
        for event in events.iter().map(|appended| &appended.event) {
            if let (EventBody::AgentExited { .. }, Some(run)) = (&event.body, event.run) {
                hub.keeper_went(Keeper::Run(run)).await;
            } else if let EventBody::UserPrompt { .. } = event.body {
                // Unfinished steps stay across a prompt that steers, so the tray keeps showing the agent's plan.
                let done = |list: &protocol::capability::output::TodoList| list.items.is_empty() || list.is_finished();
                hub.observation_gone_if::<SessionTodos>(self.chat.clone(), done).await;
            } else if let EventBody::AgentChanged { .. } = event.body {
                self.cache(hub).forgotten();
                hub.observation_gone::<SessionContext>(self.chat.clone()).await;
                hub.observation_gone::<SessionGoal>(self.chat.clone()).await;
                hub.observation_gone::<SessionTodos>(self.chat.clone()).await;
            } else if let EventBody::AgentCompacted { outcome: CompactionOutcome::Compacted { .. }, .. } = event.body {
                // The next request writes the summary.
                self.cache(hub).forgotten();
            }
        }
    }

    /// Once the chat's record says which agent it is.
    async fn runs_started(&self, hub: &Arc<Hub>, events: &[Appended], link: Option<WorkerLinkId>) {
        for event in events.iter().map(|appended| &appended.event) {
            if let (EventBody::AgentStarted { login, .. }, Some(run)) = (&event.body, event.run) {
                log_plan_launch(&self.told, run, login.as_ref());
                hub.observation_kept_by::<SessionToolServers>(self.chat.clone(), Keeper::Run(run)).await;
                self.account.started(hub, &self.chat, ReportedRun { id: run, agent: self.told.agent, link });
            }
        }
    }

    /// The feed leaves out a copy whose revision didn't move, so an event that changed nothing here costs only the
    /// read.
    async fn tell_session(&mut self, hub: &Arc<Hub>) {
        let now = match hub.announce_session(self.chat.session_id.clone()).await {
            Ok(now) => now,
            Err(e) => {
                return error!(
                    name: "session.change_untold",
                    session_id = %self.chat.session_id,
                    error = %e,
                    "Couldn't announce a change to a chat"
                );
            }
        };
        let before = std::mem::replace(&mut self.told, now);
        // Another account may belong to another organization, and another model's cache doesn't hold the conversation.
        // Only a login the hub gives moves the chat. A worker says whose its machine's login is after the agent starts,
        // which can be after its first turn.
        let given = self.told.hub_account();
        let moved = given.is_some() && given != before.account.as_ref();
        if moved || before.model != self.told.model {
            self.cache(hub).forgotten();
        }
        self.tell_cache(hub).await;
        if before.status.in_turn() && !self.told.status.in_turn() {
            hub.read_pull_request_after_turn(&self.chat.workspace_id);
            hub.read_lines_after_turn(&self.chat.workspace_id);
        }
    }

    fn question(&self, change: QuestionChange) -> HubNotice {
        match change {
            QuestionChange::Opened(open) => HubNotice::OpenQuestion(*open),
            QuestionChange::Closed { question_id, rev } => {
                let record = RecordKey::OpenQuestion { session_id: self.chat.session_id.clone(), question_id };
                HubNotice::Removed { record, rev }
            }
        }
    }

    async fn tell_subagents(&self, hub: &Hub, events: Vec<Appended>) {
        let subagents: Vec<SubagentId> = events.into_iter().flat_map(|event| event.subagents).collect();
        if !subagents.is_empty()
            && let Err(e) = hub.announce_subagents(self.chat.session_id.clone(), subagents).await
        {
            error!(
                name: "session.subagent_untold",
                session_id = %self.chat.session_id,
                error = %e,
                "Couldn't announce a change to a subagent"
            );
        }
    }

    async fn reported(&mut self, hub: &Arc<Hub>, run: RunId, report: Report, link: Option<WorkerLinkId>) {
        if let Report::Cache { request } = &report {
            let expired = self.cache(hub).asked(request, hub.now_ms());
            if let Some(expired) = expired {
                self.log_soon(hub, expired);
            }
            return self.tell_cache(hub).await;
        }
        if let Report::AccountLimits { limits, complete, gone } = report {
            let told = LimitsTold { limits, complete, gone };
            let run = ReportedRun { id: run, agent: self.told.agent, link };
            return self.account.limits(hub, &self.chat, run, told).await;
        }
        let context = matches!(report, Report::Context { .. });
        hub.agent_reported(&self.chat, run, report).await;
        if context {
            context_changed(hub, &self.chat).await;
        }
    }

    /// Off the chat's task, which has to make the commit.
    fn log_soon(&self, hub: &Arc<Hub>, body: EventBody) {
        let (hub, id) = (hub.clone(), self.chat.session_id.clone());
        let logged = async move {
            let logged = async {
                let chat = hub.scheduled_session(&id).await?;
                chat.change(move |store, chat| store.log(chat, &body)).await
            };
            if let Err(e) = logged.await {
                error!(name: "session.event_unrecorded", error = %e, "Couldn't record an event");
            }
        };
        tokio::spawn(logged.instrument(spans::session(&self.chat.workspace_id, &self.chat.session_id)));
    }

    async fn tell_cache(&mut self, hub: &Hub) {
        if !self.told.status.is_working()
            && let Some(cache) = &mut self.cache
        {
            cache.tell(hub, &self.chat).await;
        }
    }

    fn cache(&mut self, hub: &Hub) -> &mut ChatCache {
        self.cache.get_or_insert_with(|| ChatCache::told_of(hub, &self.chat))
    }
}
