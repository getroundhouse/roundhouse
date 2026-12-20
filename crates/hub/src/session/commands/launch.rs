use std::sync::Arc;

use protocol::capability::Capabilities;
use protocol::capability::conversation::Start;
use protocol::capability::settings::Settings;
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::event::{EventBody, ExitReason};
use protocol::model::{AccountId, AgentKind, GithubRepositoryName, InteractionMode, RunCapabilities, RunId};
use protocol::worker::{AgentSpec, AgentStarted, AgentStop};
use tracing::{error, info, warn};

use super::super::chat_settings::ChatSettings;
use super::super::had_servers::HadServers;
use super::super::{AgentRun, Command, LiveSession, Origin};
use crate::hub::Hub;
use crate::logins::{Handed, Launching, NO_ACCOUNT_TO_SPARE};
use crate::store::Store;
use crate::tool_servers::ServersAsSent;
use crate::worker_link::WorkerLink;

struct Launch {
    cli_source: protocol::model::CliSource,
    cwd: String,
    env: Vec<(String, String)>,
    /// The login [`Hub::launching`] chose, or `None` to run it under its machine's login.
    login: Option<Handed>,
    /// If it's on github.com.
    repository: Option<GithubRepositoryName>,
}

impl LiveSession {
    pub(super) async fn ensure_agent(&self) -> Result<Arc<WorkerLink>, ApiError> {
        let hub = self.hub()?;
        let link = hub.ensure_worker(&self.workspace_id).await?;
        let known = self.state.lock().agent;
        if known.is_some_and(|agent| agent.link == link.id) {
            // Unless its worker said it stopped, which is asked nothing more and isn't replaced until it has gone.
            self.stopped_agent_has_gone()?;
            return Ok(link);
        }
        if let Some(previous) = known {
            // The worker was replaced before its loss reached this session.
            self.agent_lost(previous.link, ExitReason::WorkerLost).await;
        }
        let (workspace, cwd) = hub.ready_workspace(&self.workspace_id).await?.into_parts();
        let mut env = hub.workspace_env(&workspace).await?;
        let repository = hub.github_repository_of(&workspace).await?;
        env.push(("CONDUCTOR_SESSION_ID".to_string(), self.id.to_string()));
        let _nothing_changes_meanwhile = self.configuring.lock().await;
        if self.closed_since_asked() {
            return Err(ApiError::new(ErrorCode::Conflict, "this chat is closed"));
        }
        let on = self.state.lock().login.clone();
        let login = match hub.launching(self.agent(), on).await? {
            Launching::Handed(handed) => Some(handed),
            Launching::Ambient => None,
            Launching::NoAccountToSpare => {
                self.needs_an_account(&hub).await?;
                return Err(ApiError::new(ErrorCode::Conflict, NO_ACCOUNT_TO_SPARE));
            }
        };
        let cli_source = hub.cli_source(&self.workspace_id, self.agent()).await?;
        self.start_agent(&hub, &link, Launch { cli_source, cwd, env, login, repository }).await?;
        Ok(link)
    }

    /// Records that the chat needs an account, so it says so until the chat is on one.
    async fn needs_an_account(&self, hub: &Hub) -> Result<(), ApiError> {
        let _in_order = self.recording.lock().await;
        let id = self.id.clone();
        if hub.blocking(move |store| store.needs_an_account(&id)).await? {
            self.announce(hub).await?;
        }
        Ok(())
    }

    /// Asks for the agent to be started, if the chat waits on nothing, once what's asked of the session before this is
    /// done.
    pub(crate) fn wake_agent(&self) {
        if let Err(e) = self.commands.try_send(Command::WakeAgent) {
            warn!(
                name: "session.start_unasked",
                session_id = %self.id,
                error = %e,
                "Couldn't ask for the agent to be started"
            );
        }
    }

    /// It needs no prompt: a CLI started again lists its tasks again and asks after them, as
    /// `docs/reference/claude-cli.md` says. One that was cut off, or held for the person, is left for them.
    pub(super) async fn handle_wake_agent(&self) {
        let Ok(hub) = self.hub() else { return };
        let waiting_on_nothing = {
            let progress = &self.state.lock().progress;
            progress.status.between_turns() && !progress.queue.is_held()
        };
        if self.agent_running() {
            return;
        }
        if !waiting_on_nothing || self.closed_since_asked() || self.can_be_asked(&hub).await.is_err() {
            if let Err(e) = self.unlist_waits().await {
                warn!(
                    name: "session.wait_not_cleared",
                    session_id = %self.id,
                    error = %e,
                    "Couldn't take a wait that's over off the chat's list"
                );
            }
            return;
        }
        if let Err(e) = self.ensure_agent().await {
            warn!(
                name: "session.start_failed",
                session_id = %self.id,
                error = %e,
                "Couldn't start the agent to hear how its wait ended"
            );
            self.record_start_failed(&e).await;
        }
    }

    /// Ends what it had asked approval for, since it won't hear the answer.
    pub(super) async fn record_start_failed(&self, e: &ApiError) {
        self.cancel_approvals(None).await;
        let failed = EventBody::AgentExited {
            reason: ExitReason::StartFailed,
            code: None,
            signal: None,
            stderr_tail: vec![e.message.clone()],
        };
        self.record_or_log(Origin::Hub, failed).await;
    }

    async fn starting_with(&self, hub: &Hub) -> Result<(Start, ChatSettings, InteractionMode), ApiError> {
        let (opened, conversation, settings, interaction) = {
            let state = self.state.lock();
            (state.agent_opened, state.agent_session_id.clone(), state.settings.clone(), state.interaction.mode())
        };
        let start = self.conversation_start(hub, opened, conversation).await?;
        Ok((start, settings, interaction))
    }

    /// Starts the agent, making its run the session's before the launch, so the new agent's first deltas aren't taken
    /// for a replaced agent's and dropped.
    async fn start_agent(&self, hub: &Hub, link: &WorkerLink, launch: Launch) -> Result<(), ApiError> {
        let Launch { cli_source, cwd, env, login, repository } = launch;
        let (start, kept, interaction) = self.starting_with(hub).await?;
        let resumed = matches!(start, Start::Resume { .. });
        let settings = self.launched_with(hub, kept)?;
        let asked = hub.blocking(Store::next_run).await?;
        self.record_login(hub, asked, login.as_ref()).await?;
        // Before the launch, so the new agent's first events aren't recorded ahead of its start.
        let build = link.said_build().map(str::to_string);
        let previous_build = self.previous_build(hub, build.as_deref()).await;
        let plan = login.as_ref().and_then(|h| h.access_ends_at_ms.map(|ends| (h.account.clone(), ends)));
        let spec = AgentSpec {
            cli_source,
            session_id: self.id.clone(),
            run: asked,
            agent: self.agent(),
            cwd,
            start,
            settings,
            env,
            tools_token: Some(hub.tools_for(&self.workspace_id, &self.id, link).await?),
            chat_questions: true,
            login: login.map(|handed| handed.login),
            repository,
            interaction,
            browser: hub.browser.is_on(),
            computer: hub.computer_on(),
            codex_apps: self.agent() == AgentKind::Codex && hub.codex_apps_on(),
        };
        let starting = AgentRun { link: link.id, run: asked };
        // As of now, so one signed in to or edited while the agent starts is looked at once it has.
        let has = link.tool_servers().borrow().clone();
        self.state.lock().agent = Some(starting);
        self.run_keeps_its_tool_servers(hub, asked).await;
        let AgentStarted { pid, run, already_running, capabilities } =
            self.launch(link, spec, plan).await.inspect_err(|_| {
                let mut state = self.state.lock();
                if state.agent == Some(starting) {
                    state.agent = None;
                }
            })?;
        let claims = RunCapabilities { run, claims: capabilities };
        let current = self.take_started(starting, already_running, &claims, has, interaction);
        self.forget_other_run_logins(hub, run).await;
        if already_running {
            // Its start, which recorded them, may be from before the record let go of them, as when its worker's
            // connection dropped.
            self.keep_claims(hub, claims).await;
        } else {
            // Whatever is still open was asked by a process that no longer exists.
            self.cancel_approvals(None).await;
            let capabilities = Some(claims.claims);
            let started = EventBody::AgentStarted { pid, resumed, build, previous_build, capabilities };
            self.record_or_log(Origin::Run { run, current, numbered: None }, started).await;
        }
        // The mode may have changed while it launched, and a tool server been signed in to or edited.
        if current {
            self.wake_the_mode();
            self.wake_reconnects();
        }
        Ok(())
    }

    /// The chat's settings to launch with, in the mode its kind starts in if it doesn't offer the chat's, which the
    /// agent went into by itself, since that can't be asked for.
    fn launched_with(&self, hub: &Hub, mut kept: ChatSettings) -> Result<Settings, ApiError> {
        let kind = hub.agent(self.agent())?;
        if !kind.modes().contains(&kept.mode)
            && let Some(starts_in) = kind.default_mode()
        {
            kept.mode = starts_in;
        }
        Ok(kept.settings())
    }

    /// An agent that was already running keeps the run it started with. A new one can exit before its worker's reply
    /// arrives, and then its exit has already been recorded, so it isn't made current again.
    fn take_started(
        &self,
        starting: AgentRun,
        already_running: bool,
        claims: &RunCapabilities,
        has: ServersAsSent,
        interaction: InteractionMode,
    ) -> bool {
        let run = claims.run;
        let mut state = self.state.lock();
        let current = already_running || state.agent == Some(starting);
        if current {
            state.agent = Some(AgentRun { link: starting.link, run });
            // With it, so nothing is asked of it that its claims don't allow.
            state.capabilities = Some(claims.clone());
            if !already_running {
                state.had_servers = Some(HadServers::launched(run, has));
            } else if !state.had_servers.as_ref().is_some_and(|had| had.is_of(run)) {
                state.had_servers = Some(HadServers::not_known(run));
            }
            state.mode_told = (!already_running).then_some((run, interaction));
        }
        current
    }

    /// Records the login a run is launched under before the launch is sent, so no agent runs under a login the hub gave
    /// it without the hub's record of whose it is, since the token doesn't say.
    ///
    /// A session on no login yet given one is put on its kind's default, and the session's copy follows the row at
    /// once, so every later launch is under the same login. One given none is put on the ambient login only once its
    /// worker says whose that is.
    async fn record_login(&self, hub: &Hub, asked: RunId, login: Option<&Handed>) -> Result<(), ApiError> {
        let Some(Handed { account, placed, .. }) = login else { return Ok(()) };
        let _in_order = self.recording.lock().await;
        let (id, filed) = (self.id.clone(), account.clone());
        let placed = *placed;
        let recorded = hub.blocking(move |store| store.record_run_login(&id, asked, &filed, placed)).await?;
        self.state.lock().login = recorded.on;
        if recorded.forgot_cache {
            self.cache_forgotten().await;
        }
        if let Some(record) = recorded.account_changed {
            hub.notify(HubNotice::Account(record));
        }
        if recorded.session_changed
            && let Err(e) = self.announce(hub).await
        {
            error!(
                name: "session.login_untold",
                session_id = %self.id,
                error = %e,
                "Couldn't announce which login the chat is on"
            );
        }
        Ok(())
    }

    /// Launches the agent, and fails if its run claims what it can't be held to.
    async fn launch(
        &self,
        link: &WorkerLink,
        spec: AgentSpec,
        plan: Option<(AccountId, i64)>,
    ) -> Result<AgentStarted, ApiError> {
        if matches!(spec.start, Start::Handoff { .. }) {
            link.check_handoff(spec.agent)?;
        }
        let started: AgentStarted = link.call(spec).await?;
        // A worker that found the agent still running left it on the access it had before.
        if !started.already_running
            && let Some((account_id, expires_at_ms)) = plan
        {
            info!(
                name: "login.plan_launch",
                session_id = %self.id,
                run = started.run.get(),
                %account_id,
                expires_at_ms,
                "Started the agent with access to a ChatGPT plan"
            );
        }
        self.held_to(link, &started.capabilities).await?;
        Ok(started)
    }

    /// Forgets the logins the session's other runs were given. It's called only once the worker says the agent started,
    /// since a call that failed doesn't say it didn't. Logins that couldn't be forgotten are only logged, and the next
    /// launch's reply tries again.
    async fn forget_other_run_logins(&self, hub: &Hub, run: RunId) {
        let id = self.id.clone();
        if let Err(e) = hub.blocking(move |store| store.forget_other_run_logins(&id, run)).await {
            warn!(
                name: "session.logins_unforgotten",
                session_id = %self.id,
                error = e.message,
                "Couldn't forget the logins earlier launches were given"
            );
        }
    }

    /// A claim that needs another without it means nothing, as [`Capabilities::unmet_needs`] says. *Unconfirmed.*
    async fn held_to(&self, link: &WorkerLink, claims: &Capabilities) -> Result<(), ApiError> {
        let unmet = claims.unmet_needs();
        if unmet.is_empty() {
            return Ok(());
        }
        warn!(
            name: "session.run_refused",
            session_id = %self.id,
            ?unmet,
            "Refusing a run that claims what needs claims it doesn't make"
        );
        // Only said, since the launch fails either way, and the run isn't made current, so nothing it says is taken as
        // the session's.
        if let Err(e) = link.call(AgentStop { session_id: self.id.clone() }).await {
            warn!(
                name: "session.run_not_stopped",
                session_id = %self.id,
                error = e.message,
                "Couldn't stop a run whose claims it can't be held to"
            );
        }
        let message = "the agent said it can do things that need others it didn't say it can do, so it was stopped";
        Err(ApiError::new(ErrorCode::Worker, message))
    }

    /// A write outside any event, which repairs a record that let go of what the run's start set, as
    /// `docs/principles/observations.md` says. One that can't be recorded is only said: the run is held to them all the
    /// same.
    pub(super) async fn keep_claims(&self, hub: &Hub, claims: RunCapabilities) {
        let _in_order = self.recording.lock().await;
        if self.state.lock().agent.is_none_or(|agent| agent.run != claims.run) {
            return;
        }
        let id = self.id.clone();
        match hub.blocking(move |store| store.set_claims(&id, &claims)).await {
            Ok(true) => {}
            // The record held them already, as when a hub carried on with the run.
            Ok(false) => return,
            Err(e) => {
                warn!(
                    name: "session.claims_unrecorded",
                    session_id = %self.id,
                    error = e.message,
                    "Couldn't record what a run found running claims"
                );
                return;
            }
        }
        if let Err(e) = self.announce(hub).await {
            warn!(
                name: "session.claims_unsaid",
                session_id = %self.id,
                error = e.message,
                "Couldn't say what a run found running claims"
            );
        }
    }

    /// Compared by version, as a hub compares a worker's version with the hub's, so every build that isn't stamped is
    /// one.
    async fn previous_build(&self, hub: &Hub, build: Option<&str>) -> Option<String> {
        let (build, id) = (build?, self.id.clone());
        match hub.blocking(move |store| store.last_agent_build(&id)).await {
            Ok(last) => last.filter(|last| last != build),
            Err(e) => {
                warn!(
                    name: "session.build_unread",
                    session_id = %self.id,
                    error = e.message,
                    "Couldn't read which build the agent last ran on"
                );
                None
            }
        }
    }
}
