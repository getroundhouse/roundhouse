use serde::{Deserialize, Serialize};

use super::{Reply, Request, ToolsToken, WorkerRequest, WorkerResponse};
use crate::capability::Capabilities;
use crate::capability::conversation::Start;
use crate::capability::settings::Settings;
use crate::model::{AgentKind, AgentLogin, GithubRepositoryName, InteractionMode, RunId, SessionId};

/// Starts the session's agent, unless it's running already.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AgentSpec {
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
}

impl Request for AgentSpec {
    type Reply = AgentStarted;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::AgentStart(self)
    }
}

/// `run` is the one already going if `already_running` is set.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AgentStarted {
    pub pid: u32,
    pub run: RunId,
    pub already_running: bool,
    pub capabilities: Box<Capabilities>,
}

impl Reply for AgentStarted {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::AgentStarted(started) = response else { return Err(response) };
        Ok(started)
    }
}

/// One capability-checked request. A worker refuses one its run doesn't offer as `Unsupported`, before acting on it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AgentControl {
    pub session_id: SessionId,
    #[serde(flatten)]
    pub control: crate::capability::Control,
}

impl Request for AgentControl {
    type Reply = Delivery;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::AgentControl(self)
    }
}

/// Resolves once the process has exited.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AgentStop {
    pub session_id: SessionId,
}

impl Request for AgentStop {
    type Reply = Delivery;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::AgentStop(self)
    }
}

/// What comes of it reaches the hub as what the agent says, rather than in the reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
