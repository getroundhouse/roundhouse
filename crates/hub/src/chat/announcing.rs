use std::sync::Arc;

use protocol::capability::Report;
use protocol::client::HubNotice;
use protocol::event::titles::Outcome;
use protocol::event::{CompactionOutcome, EventBody, TurnOutcome};
use protocol::model::{RecordKey, RunId, SubagentId};
use tracing::{Instrument as _, error};

use super::cache::{CacheReports, context_changed};
use super::diagnostics::{log_diagnostic, log_plan_launch};
use super::limits::{ReportedRun, RunAccount};
use crate::hub::{ChatContext, ChatGoal, ChatKey, ChatTodos, ChatToolServers, Hub, Keeper, LimitsTold};
use crate::spans;
use crate::store::{Appended, Committed, QuestionChange};
use crate::worker_link::WorkerLinkId;

/// Tells clients what a chat's task committed. The task waits for it, so everything is told in the order it was
/// committed. It never waits for another chat's task, which could be waiting for this one.
pub(crate) struct Announcer {
    agent: protocol::model::AgentKind,
    working: bool,
    chat: ChatKey,
    /// Read the first time it's wanted, from what the hub last told of it.
    cache: Option<CacheReports>,
    account: RunAccount,
}

impl Announcer {
    pub(crate) fn new(chat: ChatKey, agent: protocol::model::AgentKind) -> Self {
        Self { chat, agent, working: false, cache: None, account: RunAccount::default() }
    }

    pub(crate) fn observe(&mut self, saved: &hub_scheduling::SavedSchedule) {
        self.agent = saved.run().map_or(saved.conversation.agent, |run| run.selection.agent);
        self.working = saved.turn().is_some();
    }

    async fn tell_cache(&mut self, hub: &Hub) {
        if !self.working
            && let Some(cache) = &mut self.cache
        {
            cache.tell(hub, &self.chat).await;
        }
    }

    pub(crate) fn chat(&self) -> &ChatKey {
        &self.chat
    }

    pub(crate) async fn committed(&mut self, hub: &Arc<Hub>, committed: Committed, link: Option<WorkerLinkId>) {
        if committed.chat_changed() {
            hub.committed_chat(&self.chat);
        }
        if committed.turn_ended {
            hub.read_pull_request_after_turn(&self.chat.workspace_id);
            hub.read_lines_after_turn(&self.chat.workspace_id);
        }
        if committed.forget_cache {
            self.cache(hub).forgotten();
        }
        let workspace_changed = committed.workspace_changed();
        let Committed { mut events, told: elsewhere, account, replies, reports, archive, .. } = committed;
        for event in &events {
            log_diagnostic(&event.event, self.agent);
        }
        self.settle_observations(hub, &events).await;
        self.check_titles(hub, &events).await;
        self.runs_started(hub, &events, link).await;
        if workspace_changed || events.iter().any(|event| {
            matches!(&event.event.body, EventBody::WorkspaceTitleChecked(result) if result.check.outcome == Outcome::Changed)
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
        self.tell_cache(hub).await;
        hub.follow_up(elsewhere);
        if let Some(archive) = archive {
            hub.archive_after_turn(self.chat.chat_id.clone(), archive);
        }
    }

    async fn check_titles(&self, hub: &Arc<Hub>, events: &[Appended]) {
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
                let agent = event.answered_by.unwrap_or(self.agent);
                hub.turn_to_title(&self.chat, agent, event.seq, event.run).await;
            }
            if let EventBody::ChatTitleChecked(result) = &event.body
                && result.check.outcome == Outcome::Changed
                && !result.workspace_named
            {
                hub.chat_title_changed(&self.chat, result.previous_title.clone(), result.proposed_title.clone());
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
                hub.observation_gone_if::<ChatTodos>(self.chat.clone(), done).await;
            } else if let EventBody::AgentChanged { .. } = event.body {
                self.cache(hub).forgotten();
                hub.observation_gone::<ChatContext>(self.chat.clone()).await;
                hub.observation_gone::<ChatGoal>(self.chat.clone()).await;
                hub.observation_gone::<ChatTodos>(self.chat.clone()).await;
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
                if let Some(login) = login {
                    let id = self.chat.chat_id.clone();
                    if let Ok(Some(account)) = hub.blocking(move |store| store.run_login(&id, run)).await {
                        log_plan_launch(&self.chat.chat_id, &account, run, login);
                    }
                }
                hub.observation_kept_by::<ChatToolServers>(self.chat.clone(), Keeper::Run(run)).await;
                self.account.started(hub, &self.chat, ReportedRun { id: run, agent: self.agent, link });
            }
        }
    }

    fn question(&self, change: QuestionChange) -> HubNotice {
        match change {
            QuestionChange::Opened(open) => HubNotice::OpenQuestion(*open),
            QuestionChange::Closed { question_id, rev } => {
                let record = RecordKey::OpenQuestion { chat_id: self.chat.chat_id.clone(), question_id };
                HubNotice::Removed { record, rev }
            }
        }
    }

    async fn tell_subagents(&self, hub: &Hub, events: Vec<Appended>) {
        let subagents: Vec<SubagentId> = events.into_iter().flat_map(|event| event.subagents).collect();
        if !subagents.is_empty()
            && let Err(e) = hub.announce_subagents(self.chat.chat_id.clone(), subagents).await
        {
            error!(
                name: "chat.subagent_untold",
                chat_id = %self.chat.chat_id,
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
            return;
        }
        if let Report::AccountLimits { limits, complete, gone } = report {
            let told = LimitsTold { limits, complete, gone };
            let run = ReportedRun { id: run, agent: self.agent, link };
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
        let (hub, id) = (hub.clone(), self.chat.chat_id.clone());
        let logged = async move {
            let logged = async {
                let chat = hub.scheduler(&id).await?;
                chat.change(move |store, chat| store.log(chat, &body)).await
            };
            if let Err(e) = logged.await {
                error!(name: "chat.event_unrecorded", error = %e, "Couldn't record an event");
            }
        };
        tokio::spawn(logged.instrument(spans::chat(&self.chat.workspace_id, &self.chat.chat_id)));
    }

    fn cache(&mut self, hub: &Hub) -> &mut CacheReports {
        self.cache.get_or_insert_with(|| CacheReports::told_of(hub, &self.chat))
    }
}
