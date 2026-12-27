use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use agents::{AgentOptions, AgentOutput, AgentProcess, DrainGrace, Instructions, ToolServers};
use parking_lot::Mutex;
use protocol::attachment::NewAttachment;
use protocol::capability::Control;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AgentKind, AgentLogin, RunId, SessionId};
use protocol::paths::AGENTS_DIR;
use protocol::prompt::Prompt;
use protocol::worker::{AgentControl, AgentSpec, AgentStarted, Delivery, TitleReply, WorkerFrame};
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tracing::{Instrument as _, error_span, info, warn};

use super::holding::Holding;
use super::tool_reports::ToolReports;
use super::worker::Given;
use super::{RunningAgent, State, given_servers};
use crate::context_dir::Folder;
use crate::git_environment::required_environment;
use crate::instructions::instructions;

/// Gives up once the worker is stopping, which ends the call, so a title nobody will see can't keep it running.
pub(crate) async fn title_for(
    state: &State,
    agent: AgentKind,
    cli_source: protocol::model::CliSource,
    prompt: &Prompt<NewAttachment>,
    login: Option<AgentLogin>,
) -> Result<TitleReply, ApiError> {
    let options = one_off(state, agent, cli_source, "title", login).await?;
    let title = agents::title_for(agent, prompt, &options, &state.config.scratch_dir);
    let title = until_stopping(state, title).await?;
    Ok(TitleReply { title: title?.to_string() })
}

/// Each call gets its own numbered pid file, so the provider can stop it if this worker is killed.
async fn one_off(
    state: &State,
    agent: AgentKind,
    cli_source: protocol::model::CliSource,
    what: &str,
    login: Option<AgentLogin>,
) -> Result<AgentOptions, ApiError> {
    let cli = until_stopping(state, state.config.clis.prepare_selected(agent, cli_source, &process::Environment::NONE))
        .await??;
    let call = state.calls.fetch_add(1, Ordering::Relaxed);
    let given = state.git_environment.current();
    Ok(AgentOptions {
        pid_file: Some(state.config.state_dir.join(AGENTS_DIR).join(format!("{what}-{call}.pid"))),
        login,
        required_environment: required_environment(&given),
        drain_grace: DrainGrace(state.config.timers.agent_drain),
        ..cli.options(state.config.home.as_deref(), (*given).clone())
    })
}

/// Stopping drops the call, which stops what it started, since nobody is left to hear the answer.
async fn until_stopping<T>(state: &State, call: impl Future<Output = T>) -> Result<T, ApiError> {
    let mut stopping = state.stopping.subscribe();
    tokio::select! {
        biased;
        _ = stopping.wait_for(|stopping| *stopping) => {
            Err(ApiError::new(ErrorCode::Worker, "the worker stopped before the agent's CLI answered"))
        }
        answer = call => Ok(answer),
    }
}

pub(crate) async fn account_for(
    state: &State,
    agent: AgentKind,
    cli_source: protocol::model::CliSource,
    login: Option<AgentLogin>,
) -> Result<protocol::model::AgentAccount, ApiError> {
    let options = one_off(state, agent, cli_source, "account", login).await?;
    let account = agents::account(agent, &options, &state.config.scratch_dir);
    Ok(until_stopping(state, account).await??)
}

fn history_request(state: &State, spec: &AgentSpec) -> Option<agents::HistoryRequest> {
    if !matches!(spec.start, protocol::capability::conversation::Start::Resume { .. }) {
        return None;
    }
    let asks = Arc::clone(&state.asks);
    let (session, run) = (spec.session_id.clone(), spec.run);
    Some(agents::HistoryRequest::new(async move { asks.ask(session, protocol::worker::RecoverHistory { run }).await }))
}

fn renewals(state: &State, session: SessionId, run: RunId) -> mpsc::Sender<agents::RenewLogin> {
    let (tx, mut rx) = mpsc::channel::<agents::RenewLogin>(1);
    let asks = Arc::clone(&state.asks);
    tokio::spawn(async move {
        while let Some(agents::RenewLogin { attempt, previous, can_reuse, reply }) = rx.recv().await {
            let asked = protocol::worker::RenewAgentLogin { attempt: Some(attempt), run, previous, can_reuse };
            let answer = asks.renew_login(session.clone(), asked).await;
            let _ = reply.send(answer);
        }
    });
    tx
}

pub(crate) async fn start_agent(
    state: &Arc<State>,
    forwarders: &Arc<tokio::sync::Mutex<JoinSet<()>>>,
    mut spec: AgentSpec,
) -> Result<AgentStarted, ApiError> {
    // A first download can take minutes. Allow other starts and shutdown meanwhile.
    let cli = until_stopping(
        state,
        state.config.clis.prepare_selected(spec.agent, spec.cli_source, &process::Environment::NONE),
    )
    .await??;
    let _guard = state.start_lock.lock().await;
    if *state.stopping.borrow() {
        return Err(ApiError::new(ErrorCode::Worker, "the worker is shutting down"));
    }
    let session_id = spec.session_id.clone();
    let run = spec.run;
    let worktree = PathBuf::from(&spec.cwd);
    if let Some(agent) = state.agents.lock().get(&session_id).filter(|a| !a.process.is_gone()) {
        return Ok(AgentStarted {
            pid: agent.process.pid(),
            run: agent.run,
            already_running: true,
            capabilities: Box::new(agent.process.capabilities()),
        });
    }
    let (tx, rx) = mpsc::channel(1024);
    let (listings, received) = mpsc::channel(32);
    let agent_file = |extension: &str| {
        state.config.state_dir.join(AGENTS_DIR).join(run_file_name(&worktree, &session_id, run, extension))
    };
    make_context_folder(&session_id, &worktree).await;
    let given = state.git_environment.current();
    let questions = agents::ChatQuestions::for_launch(&spec);
    let given_tools = tools_for(state, &mut spec, agent_file("mcp.json"), listings, questions.clone()).await?;
    let (tools, leased) = given_tools.unzip();
    let options = AgentOptions {
        pid_file: Some(agent_file("pid")),
        tools,
        questions,
        instructions: Some(Instructions {
            text: instructions(spec.repository.as_ref()),
            file: agent_file("instructions.txt"),
        }),
        // Taken out of the spec, so the agent's options hold the one copy.
        history: history_request(state, &spec),
        renewal: spec.login.as_ref().map(|_| renewals(state, session_id.clone(), run)),
        login: spec.login.take(),
        required_environment: required_environment(&given),
        drain_grace: DrainGrace(state.config.timers.agent_drain),
        ..cli.options(state.config.home.as_deref(), (*given).clone())
    };
    let tools: Given = Arc::new(Mutex::new(options.tools.clone()));
    let span = error_span!(parent: None, "agent", %session_id, %run);
    let starting = Box::pin(agents::spawn(spec, tx, options).instrument(span.clone()));
    let process = until_stopping(state, starting).await??;
    let (pid, capabilities) = (process.pid(), Box::new(process.capabilities()));
    info!(name: "agent.started", pid, %session_id, %run, "Started an agent");
    // Replaces an entry whose process has gone. Its forwarder finishes delivering its last output.
    let running = RunningAgent::new(process, run, tools.clone(), leased.flatten());
    let holding = running.holding.clone();
    state.agents.lock().insert(session_id.clone(), running);
    let reports = ToolReports::new(tools, received);
    let forwarding = forward_output(state.clone(), session_id, run, worktree, reports, holding, rx);
    forwarders.lock().await.spawn(forwarding.instrument(span));
    Ok(AgentStarted { pid, run, already_running: false, capabilities })
}

/// Named by run, since a replaced agent can remove its files after its replacement started, and a CLI whose
/// `--mcp-config` file has gone doesn't start. Starts with the worktree's folder name, so `ps` shows which worktree
/// a Claude CLI works in.
fn run_file_name(worktree: &Path, session_id: &SessionId, run: RunId, extension: &str) -> String {
    let name = format!("{session_id}-{run}.{extension}");
    match worktree.file_name() {
        Some(folder) => format!("{}.{name}", folder.to_string_lossy()),
        None => name,
    }
}

/// An agent can work without the folder its instructions send its own files to, so failing is logged rather than
/// stopping the start.
async fn make_context_folder(session_id: &SessionId, worktree: &Path) {
    let at = worktree.to_path_buf();
    let made = tokio::task::spawn_blocking(move || Folder::Context.make(&at).map(drop))
        .await
        .unwrap_or_else(|e| Err(std::io::Error::other(e)));
    if let Err(e) = made {
        warn!(
            name: "worktree.context_unmade",
            %session_id,
            worktree = %worktree.display(),
            error = %e,
            "Couldn't make a worktree's .context folder"
        );
    }
}

/// The CLI can discover servers during launch. If spawning fails, dropping the lease revokes its computer token.
async fn tools_for(
    state: &State,
    spec: &mut AgentSpec,
    config: PathBuf,
    listings: mpsc::Sender<crate::tools::Listing>,
    questions: agents::ChatQuestions,
) -> Result<Option<(ToolServers, Option<crate::tools::Lease>)>, ApiError> {
    let Some(token) = spec.tools_token.take() else { return Ok(None) };
    let Some(crate::tools::Addresses { tools: tools_url, browser, computer, servers: hubs }) =
        state.tools.addresses().await
    else {
        let why = "the worker doesn't serve Roundhouse's tools, so it starts no agent that was given a token for them";
        return Err(ApiError::new(ErrorCode::Worker, why));
    };
    let caller = crate::tools::Caller {
        questions,
        listings,
        session_id: spec.session_id.clone(),
        worktree: PathBuf::from(&spec.cwd),
    };
    let caller = state.tools.admit(token.clone(), caller);
    let lease = spec.computer.then(|| state.tools.computers.lease(caller, spec.run));
    let computer = lease.as_ref().map(|lease| agents::ComputerServer { url: computer, token: lease.token() });
    let browser_url = spec.browser.then_some(browser);
    Ok(Some((ToolServers { tools_url, browser_url, computer, hubs, token, config }, lease)))
}

async fn forward_output(
    state: Arc<State>,
    session_id: SessionId,
    run: RunId,
    worktree: PathBuf,
    mut reports: ToolReports,
    holding: Arc<Holding>,
    mut output: mpsc::Receiver<AgentOutput>,
) {
    while let Some(item) = reports.next(&mut output).await {
        let frame = match item {
            AgentOutput::Event { body, raw, mut attachments, timing } => {
                holding.said(&body);
                let (body, linked) = crate::linked_images::keep_in(&worktree, body).await;
                attachments.extend(linked);
                WorkerFrame::AgentEvent {
                    session_id: session_id.clone(),
                    run,
                    body,
                    raw,
                    attachments,
                    timing,
                    seq: None,
                }
            }
            AgentOutput::Delta(delta) => WorkerFrame::AgentDelta { session_id: session_id.clone(), run, delta },
            AgentOutput::Retrying(retrying) => {
                WorkerFrame::AgentRetrying { session_id: session_id.clone(), run, retrying }
            }
            AgentOutput::Report(report) => WorkerFrame::AgentReport {
                session_id: session_id.clone(),
                run,
                report,
                timing: AgentOutput::worker_time(),
                seq: None,
            },
            AgentOutput::Exited { code, signal, stderr_tail, requested } => {
                {
                    let mut agents = state.agents.lock();
                    if agents.get(&session_id).is_some_and(|agent| agent.run == run) {
                        agents.remove(&session_id);
                    }
                }
                let body = AgentOutput::exit_event(code, signal, stderr_tail, requested);
                holding.said(&body);
                WorkerFrame::AgentEvent {
                    session_id: session_id.clone(),
                    run,
                    body,
                    raw: None,
                    attachments: Vec::new(),
                    seq: None,
                    timing: AgentOutput::worker_time(),
                }
            }
        };
        state.outbox.send(frame).await;
    }
}

pub(crate) async fn stop_agent(state: &State, session_id: &SessionId) -> Result<Delivery, ApiError> {
    // Includes one that's on its way out: this resolves once it has finished.
    let agent = state.agents.lock().get(session_id).map(|agent| agent.process.clone());
    match agent {
        Some(agent) => {
            agent.stop().await;
            Ok(Delivery::Delivered)
        }
        None => Ok(Delivery::AgentNotRunning),
    }
}

/// Notes what's handed of the line first, since the agent can say it took it before the reply comes.
pub(crate) async fn control_agent(state: &State, request: AgentControl) -> Result<Delivery, ApiError> {
    let Some(agent) = state.live_agent(&request.session_id) else {
        return Ok(Delivery::AgentNotRunning);
    };
    if !request.control.allowed(&agent.capabilities()) {
        return Err(ApiError::new(ErrorCode::Unsupported, "the run does not offer this control"));
    }
    if let Control::SetToolServers { servers } = &request.control {
        return given_servers::set(state, &request.session_id, agent, servers).await;
    }
    let holding = state.holding(&request.session_id);
    let line = request.control.line_seq();
    if let (Some(holding), Some(seq)) = (&holding, line) {
        holding.handing(seq);
    }
    let handed = agent.control(&request.control).await;
    if let Some(holding) = &holding {
        match (&request.control, &handed, line) {
            (Control::Decide { approval, .. }, Ok(()), _) => holding.answered(approval),
            (_, Err(_), Some(seq)) => holding.refused(seq),
            _ => {}
        }
    }
    answered(handed, &*agent)
}

pub(super) fn answered(handed: Result<(), agents::AgentError>, agent: &dyn AgentProcess) -> Result<Delivery, ApiError> {
    match handed {
        Ok(()) => Ok(Delivery::Delivered),
        Err(_) if agent.is_gone() => Ok(Delivery::AgentNotRunning),
        Err(agents::AgentError::AfterTheTurn) => Ok(Delivery::AfterTheTurn),
        Err(e) => Err(e.into()),
    }
}

pub(crate) fn running_agents(state: &State) -> protocol::worker::RunningAgentsReply {
    let agents = state.agents.lock();
    let running = agents.iter().filter(|(_, agent)| !agent.process.is_gone());
    let listed = |(session_id, agent): (&SessionId, &RunningAgent)| {
        let (unread, approvals) = agent.holding.report();
        protocol::worker::RunningAgent {
            session_id: session_id.clone(),
            run: agent.run,
            capabilities: Box::new(agent.process.capabilities()),
            unread: Some(unread),
            approvals: Some(approvals),
        }
    };
    let agents = running.map(listed);
    protocol::worker::RunningAgentsReply { agents: agents.collect() }
}
