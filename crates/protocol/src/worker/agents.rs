use serde::{Deserialize, Serialize};

use super::{Reply, ToolsToken, WorkerResponse};
use crate::capability::Capabilities;
use crate::capability::conversation::Start;
use crate::capability::settings::Settings;
use crate::model::{AgentKind, AgentLogin, GithubRepositoryName, InteractionMode, RunId, SessionId};

/// One budget for another worker's install, fetching the package and preparing it. At 3 Mbps a 200 MB
/// download alone takes about nine minutes.
pub const CLI_PREPARATION: std::time::Duration = std::time::Duration::from_mins(10);

/// Starts the session's agent, unless it's running already.
#[expect(clippy::struct_excessive_bools, reason = "each is an independent wire toggle for one agent launch")]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AgentSpec {
    #[serde(default, skip_serializing_if = "crate::model::CliSource::is_managed")]
    pub cli_source: crate::model::CliSource,
    pub session_id: SessionId,
    /// Unique to this launch, so a late event or delta from a replaced agent can't be taken for the new one's.
    pub run: RunId,
    pub agent: AgentKind,
    pub cwd: String,
    #[serde(flatten)]
    pub start: Start,
    pub settings: Settings,
    /// Along with the worker's environment.
    pub env: Vec<(String, String)>,
    /// The hub keeps one per session, so every launch has the same. `None` from an older hub when the worker didn't
    /// serve the tools.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools_token: Option<ToolsToken>,
    /// This hub can serve chat questions. An adapter switches off native questions only if it can
    /// uphold the main-agent restriction too. Absent on launches from older hubs.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub chat_questions: bool,
    /// The worker keeps it only as long as the agent. `None` runs it under this machine's own login.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<AgentLogin>,
    /// `None` for one that isn't on github.com.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<GithubRepositoryName>,
    /// Changes are told with [`crate::capability::Control::Interaction`].
    #[serde(default, skip_serializing_if = "InteractionMode::is_typing")]
    pub interaction: InteractionMode,
    /// Whether the agent is given [`BROWSER_SERVER`](super::BROWSER_SERVER), which the hub sets while its browser is
    /// on. An older worker gives none.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub browser: bool,
    /// Whether the agent is given [`COMPUTER_SERVER`](super::COMPUTER_SERVER), which the hub sets while computer use is
    /// on. An older worker gives none.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub computer: bool,
    /// Whether Codex may use its hosted apps, through its `codex_apps` server. Off unless the hub turns it on,
    /// including on launches from older hubs, and always off under a hub-held login.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub codex_apps: bool,
}

/// `run` is the one already going if `already_running` is set.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AgentStarted {
    pub pid: u32,
    pub run: RunId,
    pub already_running: bool,
    pub capabilities: Box<Capabilities>,
}

/// One capability-checked request. A worker refuses one its run doesn't offer as `Unsupported`, before acting on it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AgentControl {
    pub session_id: SessionId,
    #[serde(flatten)]
    pub control: crate::capability::Control,
}

/// Resolves once the process has exited.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AgentStop {
    pub session_id: SessionId,
}

/// What comes of it reaches the hub as what the agent says, rather than in the reply.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    /// It took it, or for [`AgentStop`], it stopped.
    Delivered,
    /// The session has no running agent. The hub starts one and sends the request again.
    AgentNotRunning,
    /// The turn can't be steered, so it took nothing. The hub sends the prompt again once the turn ends. An older
    /// worker fails the request instead.
    AfterTheTurn,
}

impl Reply for Delivery {
    fn tagged(self) -> WorkerResponse {
        match self {
            Self::Delivered => WorkerResponse::Ok,
            Self::AgentNotRunning => WorkerResponse::AgentNotRunning,
            Self::AfterTheTurn => WorkerResponse::AfterTheTurn,
        }
    }

    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        if matches!(response, WorkerResponse::Ok) {
            return Ok(Self::Delivered);
        }
        if matches!(response, WorkerResponse::AfterTheTurn) {
            return Ok(Self::AfterTheTurn);
        }
        let WorkerResponse::AgentNotRunning = response else { return Err(response) };
        Ok(Self::AgentNotRunning)
    }
}
