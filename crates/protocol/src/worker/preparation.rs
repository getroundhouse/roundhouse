//! What a chat's next agent starts with. The hub prepares a chat before each delivery.

use std::time::Duration;

use super::executions::{LaunchRequest, Opening};
use super::{AgentSpec, CLI_PREPARATION, ToolsToken};
use crate::attachment::AttachmentFile;
use crate::model::{AgentKind, AgentLogin, ChatId, CliSource, GithubRepositoryName};

/// The worker answers once its own limit on a download is up, so the call has to outlast it.
const PREPARE_WITHIN: Duration = CLI_PREPARATION.saturating_add(Duration::from_secs(30));

#[rrpc::service]
pub trait Preparation {
    /// Replies once the agent's CLI is there, or couldn't be had, which the launch that needs it reports. The worker
    /// keeps the last preparation for as long as it runs. A delivery with none, for another agent, or with a file
    /// this doesn't place is refused.
    #[rpc(timeout = PREPARE_WITHIN)]
    fn prepare(id: ChatId, chat: ChatPreparation) -> Command<Result<(), PrepareRefusal>>;
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatPreparation {
    /// The highest wins on one connection. A new connection's first replaces whatever an earlier one prepared.
    #[n(1)]
    pub revision: u64,
    #[n(2)]
    pub agent: AgentKind,
    /// Why the hub has nothing to launch with. A prompt can still join an agent that's running.
    #[n(3)]
    pub launch: Result<LaunchInputs, String>,
    /// Every file the next prompt carries, already on the worker's disk.
    #[n(4)]
    pub files: Vec<AttachmentFile>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchInputs {
    #[n(1)]
    pub cwd: String,
    /// Along with the worker's environment.
    #[n(2)]
    pub env: Vec<(String, String)>,
    #[n(3)]
    pub cli_source: CliSource,
    /// `None` runs it under this machine's own login.
    #[n(4)]
    pub login: Option<AgentLogin>,
    /// The hub keeps one per chat, so every launch has the same.
    #[n(5)]
    pub tools_token: ToolsToken,
    /// `None` for one that isn't on github.com.
    #[n(6)]
    pub repository: Option<GithubRepositoryName>,
    #[n(7)]
    pub browser: bool,
    #[n(8)]
    pub computer: bool,
    /// Whether Codex may use its hosted apps. Always off under a hub-held login.
    #[n(9)]
    pub codex_apps: bool,
    /// Absent on hubs that discard form constraints and labels when recording the request.
    #[n(10)]
    pub server_forms: Option<bool>,
}

impl LaunchInputs {
    /// The agent `request` asks for, with these.
    pub fn spec(self, chat_id: ChatId, request: LaunchRequest) -> AgentSpec {
        let Self { cwd, env, cli_source, login, tools_token, repository, browser, computer, codex_apps, server_forms } =
            self;
        let LaunchRequest { selection, opening } = request;
        let Opening { run, mode, interaction, start } = opening;
        AgentSpec {
            cli_source,
            chat_id,
            run,
            agent: selection.agent,
            cwd,
            start,
            settings: selection.into_settings(Some(mode)),
            env,
            tools_token: Some(tools_token),
            chat_questions: true,
            server_forms: server_forms.unwrap_or(false),
            login,
            repository,
            interaction,
            browser,
            computer,
            codex_apps,
        }
    }
}

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrepareRefusal {
    /// A newer preparation of the chat has arrived.
    #[n(1)]
    Superseded,
    #[n(2)]
    Stopping,
}
