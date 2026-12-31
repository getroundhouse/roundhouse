use std::path::{Path, PathBuf};
use std::sync::Arc;

use agents::{AgentError, AgentOptions, AgentOutput, AgentProcess, ChatQuestions, Instructions, ToolServers};
use agents_managed::AgentCli;
use protocol::model::{ChatId, RunId};
use protocol::paths::AGENTS_DIR;
use protocol::worker::executions::LaunchRequest;
use protocol::worker::preparation::LaunchInputs;
use protocol::worker::{AgentSpec, RenewAgentLogin};
use tokio::sync::{mpsc, watch};
use tracing::{Instrument as _, error_span, info, warn};
use worker_execution::Launch;

use super::super::super::State;
use super::super::super::tool_reports::{Details, ToolReports};
use crate::context_dir::Folder;
use crate::instructions::instructions;
use crate::tools::{Addresses, Caller, Given, Lease};

#[derive(Clone)]
pub(in crate::serve::v8) struct Ready {
    pub(in crate::serve::v8) cli: AgentCli,
    pub(in crate::serve::v8) inputs: LaunchInputs,
}

/// The agent the request asks for, which starts only once the chat has none running.
pub(in crate::serve::v8) fn launch(
    state: &Arc<State>,
    chat: &ChatId,
    ready: Result<Ready, String>,
    request: LaunchRequest,
) -> Launch {
    let run = request.opening.run;
    let (listings, received) = mpsc::channel(32);
    let given = Given::default();
    let worktree = ready.as_ref().map_or_else(|_| PathBuf::new(), |ready| PathBuf::from(&ready.inputs.cwd));
    let details = Details { worktree, reports: ToolReports::new(given.clone(), received) };
    let selection = request.selection.clone();
    let state = state.clone();
    let chat = chat.clone();
    Launch::new(run, selection, move |output, gone, turn| {
        let start = Start { turn, state, given, listings };
        let span = error_span!(parent: None, "agent", chat_id = %chat, %run);
        let starting = async move {
            let Ready { cli, inputs } = ready.map_err(AgentError::Failed)?;
            start.agent(cli, inputs.spec(chat, request), output, gone).await
        };
        Box::pin(starting.instrument(span))
    })
    .enriched_by(details)
}

struct Start {
    turn: watch::Receiver<Option<u64>>,
    state: Arc<State>,
    given: Given,
    listings: mpsc::Sender<crate::tools::Listing>,
}

impl Start {
    async fn agent(
        self,
        cli: AgentCli,
        mut spec: AgentSpec,
        output: mpsc::Sender<AgentOutput>,
        gone: watch::Sender<bool>,
    ) -> Result<Arc<dyn AgentProcess>, AgentError> {
        let state = &self.state;
        let (run, worktree) = (spec.run, PathBuf::from(&spec.cwd));
        let file = |extension: &str| {
            let name = run_file_name(&worktree, &spec.chat_id, run, extension);
            state.config.state_dir.join(AGENTS_DIR).join(name)
        };
        make_context_folder(&spec.chat_id, &worktree).await;
        let questions = ChatQuestions::for_launch(&spec);
        let (tools, lease) = self.tools(&spec, file("mcp.json"), questions.clone()).await?;
        let mut going = gone.subscribe();
        let options = AgentOptions {
            pid_file: Some(file("pid")),
            tools: Some(tools),
            questions,
            instructions: Some(Instructions {
                text: instructions(spec.repository.as_ref()),
                file: file("instructions.txt"),
            }),
            renewal: spec.login.as_ref().map(|_| renewals(state, spec.chat_id.clone(), run)),
            // Taken out of the spec, so the agent's options hold the one copy.
            login: spec.login.take(),
            gone,
            ..state.agent_options(cli)
        };
        let process = tokio::select! {
            biased;
            () = self.cancelled() => return Err(AgentError::Failed("the worker is stopping".into())),
            process = agents::spawn(spec, output, options) => process?,
        };
        info!(name: "agent.started", pid = process.pid(), "Started an agent");
        state.agents.started(run, &process);
        if let Some(lease) = lease {
            lease.started(process.clone());
            // The chat's helper goes when its agent does, whether or not anyone has read what it said.
            tokio::spawn(async move {
                let _gone = going.wait_for(|gone| *gone).await;
                drop(lease);
            });
        }
        Ok(process)
    }

    /// Resolves once nobody will want the agent, since a CLI can take a while to start. Dropping the start kills the
    /// CLI but doesn't see it exit, which an archive has to, so an archive waits for the start instead.
    async fn cancelled(&self) {
        let mut stopping = self.state.stopping.subscribe();
        let _ = stopping.wait_for(|stopping| *stopping).await;
        if self.state.archive.is_asked_for() {
            std::future::pending::<()>().await;
        }
    }

    /// The CLI can discover servers during launch. If spawning fails, dropping the lease revokes its computer token.
    async fn tools(
        &self,
        spec: &AgentSpec,
        config: PathBuf,
        questions: ChatQuestions,
    ) -> Result<(ToolServers, Option<Lease>), AgentError> {
        let tools = &self.state.tools;
        let served = spec.tools_token.clone().zip(tools.addresses().await);
        let Some((token, Addresses { tools: tools_url, browser, computer, servers: hubs })) = served else {
            let why = "the worker doesn't serve Roundhouse's tools yet, so it can't start an agent with them";
            return Err(AgentError::Failed(why.into()));
        };
        let caller = Caller {
            turn: self.turn.clone(),
            last_list: watch::Sender::new(None),
            questions,
            listings: self.listings.clone(),
            chat_id: spec.chat_id.clone(),
            run: spec.run,
            worktree: PathBuf::from(&spec.cwd),
            given: self.given.clone(),
        };
        let caller = tools.admit(token.clone(), caller);
        let lease = spec.computer.then(|| tools.computers.lease(caller, spec.run));
        let computer = lease.as_ref().map(|lease| agents::ComputerServer { url: computer, token: lease.token() });
        let browser_url = spec.browser.then_some(browser);
        let servers = ToolServers { tools_url, browser_url, computer, hubs, token, config };
        *self.given.lock() = Some(servers.clone());
        Ok((servers, lease))
    }
}

/// The agent can still work if it can't keep files in the folder its instructions name.
async fn make_context_folder(chat_id: &ChatId, worktree: &Path) {
    let at = worktree.to_path_buf();
    let made = tokio::task::spawn_blocking(move || Folder::Context.make(&at).map(drop))
        .await
        .unwrap_or_else(|e| Err(std::io::Error::other(e)));
    if let Err(e) = made {
        warn!(
            name: "worktree.context_unmade",
            %chat_id,
            worktree = %worktree.display(),
            error = %e,
            "Couldn't make a worktree's .context folder"
        );
    }
}

/// Asks whichever hub is connected when the agent needs it.
fn renewals(state: &State, chat: ChatId, run: RunId) -> mpsc::Sender<agents::RenewLogin> {
    let (tx, mut rx) = mpsc::channel::<agents::RenewLogin>(1);
    let tools = state.tools.clone();
    tokio::spawn(async move {
        while let Some(agents::RenewLogin { attempt, previous, can_reuse, reply }) = rx.recv().await {
            let asked = RenewAgentLogin { attempt: Some(attempt), run, previous, can_reuse };
            let _ = reply.send(tools.hub.renew_login(&chat, asked).await);
        }
    });
    tx
}

/// Named by run, since a replaced agent can remove its files after its replacement started, and a CLI whose
/// `--mcp-config` file has gone doesn't start. Starts with the worktree's folder name, so `ps` shows which worktree
/// a Claude CLI works in.
fn run_file_name(worktree: &Path, chat_id: &ChatId, run: RunId, extension: &str) -> String {
    let name = format!("{chat_id}-{run}.{extension}");
    match worktree.file_name() {
        Some(folder) => format!("{}.{name}", folder.to_string_lossy()),
        None => name,
    }
}
