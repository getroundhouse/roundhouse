use super::ToolsToken;
use crate::capability::conversation::Start;
use crate::capability::settings::Settings;
use crate::model::{AgentKind, AgentLogin, ChatId, GithubRepositoryName, InteractionMode, RunId};

/// One budget for another worker's install, fetching the package and preparing it. At 3 Mbps a 200 MB
/// download alone takes about nine minutes.
pub const CLI_PREPARATION: std::time::Duration = std::time::Duration::from_mins(10);

/// Starts the chat's agent, unless it's running already.
#[expect(clippy::struct_excessive_bools, reason = "each is an independent wire toggle for one agent launch")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentSpec {
    pub cli_source: crate::model::CliSource,
    pub chat_id: ChatId,
    /// Unique to this launch, so a late event or delta from a replaced agent can't be taken for the new one's.
    pub run: RunId,
    pub agent: AgentKind,
    pub cwd: String,
    pub start: Start,
    pub settings: Settings,
    /// Along with the worker's environment.
    pub env: Vec<(String, String)>,
    /// The hub keeps one per chat, so every launch has the same.
    pub tools_token: Option<ToolsToken>,
    /// This hub can serve chat questions. An adapter switches off native questions only if it can
    /// uphold the main-agent restriction too. Absent on launches from older hubs.
    pub chat_questions: bool,
    /// The hub can preserve defaults, constraints and labels when it records a form.
    pub server_forms: bool,
    /// The worker keeps it only as long as the agent. `None` runs it under this machine's own login.
    pub login: Option<AgentLogin>,
    /// `None` for one that isn't on github.com.
    pub repository: Option<GithubRepositoryName>,
    /// Changes are told with [`crate::capability::Control::Interaction`].
    pub interaction: InteractionMode,
    /// Whether the agent is given [`BROWSER_SERVER`](super::BROWSER_SERVER), which the hub sets while its browser is
    /// on.
    pub browser: bool,
    /// Whether the agent is given [`COMPUTER_SERVER`](super::COMPUTER_SERVER), which the hub sets while computer use is
    /// on.
    pub computer: bool,
    /// Whether Codex may use its hosted apps, through its `codex_apps` server. Off unless the hub turns it on,
    /// including on launches from older hubs, and always off under a hub-held login.
    pub codex_apps: bool,
}
