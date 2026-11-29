//! Starting and stopping agents, forwarding what they say to the hub, and the one-off calls that title a prompt and
//! read the agent's account.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use agents::{AgentOptions, AgentOutput, BinaryLookup, DrainGrace, Instructions, ToolServers};
use protocol::attachment::NewAttachment;
use protocol::capability::{Control, Report};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AgentKind, AgentLogin, RunId, SessionId};
use protocol::paths::AGENTS_DIR;
use protocol::prompt::Prompt;
use protocol::worker::{AgentControl, AgentSpec, AgentStarted, TitleReply, WorkerFrame, WorkerResponse};
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tracing::{Instrument as _, error_span, info, warn};

use super::holding::Holding;
use super::{RunningAgent, State};
use crate::context_dir::Folder;
use crate::instructions::instructions;

/// Gives up once the worker is stopping, which ends the call, so a title nobody will see can't keep it running.
pub(crate) async fn title_for(
    state: &State,
    agent: AgentKind,
    prompt: &Prompt<NewAttachment>,
    login: Option<AgentLogin>,
) -> Result<WorkerResponse, ApiError> {
    let options = one_off(state, agent, "title", login);
    let title = agents::title_for(agent, prompt, &options, &state.config.scratch_dir);
    let title = until_stopping(state, title).await?;
    Ok(WorkerResponse::Title(TitleReply { title: title?.to_string() }))
}

/// What a one-off call to an agent's CLI runs with: a record of its own, numbered, so the provider can stop the call
/// if this worker is killed, and the login its hub sent with it, which goes with the call.
fn one_off(state: &State, agent: AgentKind, what: &str, login: Option<AgentLogin>) -> AgentOptions {
    let call = state.calls.fetch_add(1, Ordering::Relaxed);
    AgentOptions {
        binary: binary(state, agent),
        pid_file: Some(state.config.state_dir.join(AGENTS_DIR).join(format!("{what}-{call}.pid"))),
        tools: None,
        instructions: None,
        login,
        environment: (*state.credentials.given()).clone(),
        drain_grace: DrainGrace(state.config.timers.agent_drain),
    }
}

/// What `call` answers, unless the worker starts stopping first, which drops the call and so stops what it started.
/// Nobody is left to hear the answer then, and waiting for it would hold the worker up.
async fn until_stopping<T>(state: &State, call: impl Future<Output = T>) -> Result<T, ApiError> {
    let mut stopping = state.stopping.subscribe();
    tokio::select! {
        answer = call => Ok(answer),
        _ = stopping.wait_for(|stopping| *stopping) => {
            Err(ApiError::new(ErrorCode::Worker, "the worker stopped before the agent's CLI answered"))
        }
    }
}

/// The account the agent's CLI runs under here, with `login` or with this machine's own.
pub(crate) async fn account_for(
    state: &State,
    agent: AgentKind,
    login: Option<AgentLogin>,
) -> Result<WorkerResponse, ApiError> {
    let options = one_off(state, agent, "account", login);
    let account = agents::account(agent, &options, &state.config.scratch_dir);
    Ok(WorkerResponse::Account(until_stopping(state, account).await??))
}

pub(crate) async fn start_agent(
    state: &Arc<State>,
    forwarders: &Arc<tokio::sync::Mutex<JoinSet<()>>>,
    mut spec: AgentSpec,
) -> Result<WorkerResponse, ApiError> {
    let _guard = state.start_lock.lock().await;
    if state.shutting_down.load(Ordering::SeqCst) {
        return Err(ApiError::new(ErrorCode::Worker, "the worker is shutting down"));
    }
    let session_id = spec.session_id.clone();
    let run = spec.run;
    // The agent works in the worktree, which is where what its text points to is read from.
    let worktree = PathBuf::from(&spec.cwd);
    if let Some(agent) = state.agents.lock().get(&session_id).filter(|a| !a.process.is_gone()) {
        return Ok(WorkerResponse::AgentStarted(AgentStarted {
            pid: agent.process.pid(),
            run: agent.run,
            already_running: true,
            capabilities: Box::new(agent.process.capabilities()),
        }));
    }
    let (tx, rx) = mpsc::channel(1024);
    let agent_file = |extension: &str| {
        state.config.state_dir.join(AGENTS_DIR).join(run_file_name(&worktree, &session_id, run, extension))
    };
    make_context_folder(&session_id, &worktree).await;
    let options = AgentOptions {
        binary: binary(state, spec.agent),
        pid_file: Some(agent_file("pid")),
        tools: tools_for(state, &mut spec, agent_file("mcp.json")).await?,
        instructions: Some(Instructions {
            text: instructions(spec.agent, spec.repository.as_ref()),
            file: agent_file("instructions.txt"),
        }),
        // Taken out of the launch, as the tools' token is, so it's in one place: what the agent is started with, and
        // started again with, which goes when the agent does.
        login: spec.login.take(),
        environment: (*state.credentials.given()).clone(),
        drain_grace: DrainGrace(state.config.timers.agent_drain),
    };
    let tools = options.tools.clone();
    let span = error_span!(parent: None, "agent", %session_id, %run);
    let process = agents::spawn(spec, tx, options).instrument(span.clone()).await?;
    let (pid, capabilities) = (process.pid(), Box::new(process.capabilities()));
    info!(name: "agent.started", pid, %session_id, %run, "Started an agent");
    // Replaces an entry whose process has gone. Its forwarder finishes delivering its last output.
    let holding = Arc::new(Holding::default());
    state.agents.lock().insert(session_id.clone(), RunningAgent { process, run, holding: holding.clone() });
    let forwarding = forward_output(state.clone(), session_id, run, worktree, tools, holding, rx);
    forwarders.lock().await.spawn(forwarding.instrument(span));
    Ok(WorkerResponse::AgentStarted(AgentStarted { pid, run, already_running: false, capabilities }))
}

/// The name of a file a run keeps, ending in `extension`. Named by run, because a replaced agent removes its own files
/// as it finishes, which can be after its replacement has started, and a CLI whose `--mcp-config` file has gone doesn't
/// start at all. It starts with the worktree's folder name, so a CLI given the files on its command line, as Claude's is,
/// says which worktree it works in, and a listing of processes, such as `ps`'s, finds it by that name. Codex and
/// Antigravity are given the tools and their instructions over their protocols, so nothing on their command lines names
/// the worktree.
fn run_file_name(worktree: &Path, session_id: &SessionId, run: RunId, extension: &str) -> String {
    let name = format!("{session_id}-{run}.{extension}");
    match worktree.file_name() {
        Some(folder) => format!("{}.{name}", folder.to_string_lossy()),
        None => name,
    }
}

/// Makes the folder the agent's instructions send it to for what it makes for its own use. An agent can work without
/// it, though what it keeps there may then show as changes, or go elsewhere, so failing is logged rather than stopping
/// the start.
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

/// Where the agent reaches the worker's tools, and the hub's tool servers as it last set them: at the addresses they're
/// served on, with the token its hub gave it, which lets its calls through from then on, told to its CLI in `config`.
/// `None` when the hub gave it none. An agent its hub gave a token never starts without the tools, so one is refused
/// while they aren't served, as once the worker is stopping, which a hub that had it serve them just before can still
/// find.
async fn tools_for(state: &State, spec: &mut AgentSpec, config: PathBuf) -> Result<Option<ToolServers>, ApiError> {
    let Some(token) = spec.tools_token.take() else { return Ok(None) };
    let Some(crate::tools::Addresses { tools: tools_url, servers: hubs }) = state.tools.addresses().await else {
        let why = "the worker doesn't serve Roundhouse's tools, so it starts no agent that was given a token for them";
        return Err(ApiError::new(ErrorCode::Worker, why));
    };
    let caller = crate::tools::Caller { session_id: spec.session_id.clone(), worktree: PathBuf::from(&spec.cwd) };
    state.tools.admit(token.clone(), caller);
    Ok(Some(ToolServers { tools_url, hubs, token, config }))
}

/// Sends on what the agent says, in order, with the images its text points to in `worktree`, and with which of its tool
/// servers are the hub's, as it was launched with `tools`.
async fn forward_output(
    state: Arc<State>,
    session_id: SessionId,
    run: RunId,
    worktree: PathBuf,
    tools: Option<ToolServers>,
    holding: Arc<Holding>,
    mut output: mpsc::Receiver<AgentOutput>,
) {
    while let Some(item) = output.recv().await {
        let frame = match item {
            AgentOutput::Event { body, raw, mut attachments } => {
                holding.said(&body);
                let (body, linked) = crate::linked_images::keep_in(&worktree, body).await;
                attachments.extend(linked);
                WorkerFrame::AgentEvent { session_id: session_id.clone(), run, body, raw, attachments, seq: None }
            }
            AgentOutput::Delta(delta) => WorkerFrame::AgentDelta { session_id: session_id.clone(), run, delta },
            AgentOutput::Retrying(retrying) => {
                WorkerFrame::AgentRetrying { session_id: session_id.clone(), run, retrying }
            }
            AgentOutput::Report(report) => {
                let report = match (report, &tools) {
                    (Report::ToolServers { servers }, Some(tools)) => {
                        Report::ToolServers { servers: tools.saying_which_are_the_hubs(servers) }
                    }
                    (report, _) => report,
                };
                WorkerFrame::AgentReport { session_id: session_id.clone(), run, report, seq: None }
            }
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
                }
            }
        };
        state.outbox.send(frame).await;
    }
}

pub(crate) async fn stop_agent(state: &State, session_id: &SessionId) -> Result<WorkerResponse, ApiError> {
    // Includes one that's on its way out: this resolves once it has finished.
    let agent = state.agents.lock().get(session_id).map(|agent| agent.process.clone());
    match agent {
        Some(agent) => {
            agent.stop().await;
            Ok(WorkerResponse::Ok)
        }
        None => Ok(WorkerResponse::AgentNotRunning),
    }
}

fn binary(state: &State, agent: AgentKind) -> BinaryLookup {
    BinaryLookup {
        explicit: match agent {
            AgentKind::Claude => state.config.claude_bin.clone(),
            AgentKind::Codex => state.config.codex_bin.clone(),
            AgentKind::Antigravity => state.config.antigravity_bin.clone(),
            AgentKind::Unknown => None,
        },
        path: state.config.path.clone(),
        home: state.config.home.clone(),
    }
}

/// Hands the agent what its hub asks, noting what it's handed of the line before it is, since the agent can say it took it
/// before the reply comes, as [`holding`](super::holding) says.
pub(crate) async fn control_agent(state: &State, request: AgentControl) -> Result<WorkerResponse, ApiError> {
    let Some(agent) = state.live_agent(&request.session_id) else {
        return Ok(WorkerResponse::AgentNotRunning);
    };
    if !request.control.allowed(&agent.capabilities()) {
        return Err(ApiError::new(ErrorCode::Unsupported, "the run does not offer this control"));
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
    match handed {
        Ok(()) => Ok(WorkerResponse::Ok),
        Err(_) if agent.is_gone() => Ok(WorkerResponse::AgentNotRunning),
        Err(agents::AgentError::AfterTheTurn) => Ok(WorkerResponse::AfterTheTurn),
        Err(e) => Err(e.into()),
    }
}

/// Those whose process hasn't gone, which is every one whose session a hub connecting again can carry on with, with what
/// the worker holds of each one's line.
pub(crate) fn running_agents(state: &State) -> WorkerResponse {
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
    WorkerResponse::RunningAgents(protocol::worker::RunningAgentsReply { agents: agents.collect() })
}
