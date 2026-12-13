use std::collections::BTreeMap;
use std::sync::Arc;

use protocol::capability::Report;
use protocol::capability::setup::{ServerIcon, ServerName, ServerState, ServerTool, ToolServerState};
use serde_json::{Value, json};
use tracing::debug;

use super::why::why;
use crate::codex::running::Shared;
use crate::codex::subagents::Scope;
use crate::{AgentError, AgentOutput};

/// By name, so two reports of the same are equal. Held while it's reported, so a report never follows a newer one.
#[derive(Default)]
pub(in crate::codex) struct ToolServers {
    servers: BTreeMap<ServerName, Server>,
    moves: u64,
}

#[derive(Clone)]
struct Server {
    report: ToolServerState,
    came_to: CameTo,
    moved: u64,
}

#[derive(Clone, PartialEq, Eq)]
enum CameTo {
    Starting,
    Ready,
    Failed { reason: Option<String>, why: Option<String> },
    Cancelled,
    Unknown,
}

impl CameTo {
    fn of(params: &Value) -> Self {
        match params["status"].as_str() {
            Some("starting") => CameTo::Starting,
            Some("ready") => CameTo::Ready,
            Some("failed") => CameTo::Failed {
                reason: params["failureReason"].as_str().map(str::to_owned),
                why: params["error"].as_str().and_then(why),
            },
            Some("cancelled") => CameTo::Cancelled,
            _ => CameTo::Unknown,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Moved {
    NothingNew,
    Said,
    /// Codex can say more of it, as of this move.
    MoreToAsk(u64),
}

impl Server {
    fn settled(&self) -> bool {
        match self.came_to {
            CameTo::Ready | CameTo::Failed { .. } | CameTo::Cancelled => true,
            CameTo::Starting | CameTo::Unknown => false,
        }
    }
}

impl ToolServers {
    /// A settled server is shown as it settled until it settles otherwise, since [`reload`] has Codex start every
    /// failed server again and say each connected one is ready. The one asked for is starting from then.
    fn moved(&mut self, name: &ServerName, params: &Value) -> Moved {
        let came_to = CameTo::of(params);
        let again = |had: &Server| had.settled() && came_to == CameTo::Starting;
        if self.servers.get(name).is_some_and(|had| had.came_to == came_to || again(had)) {
            return Moved::NothingNew;
        }
        self.moves += 1;
        let (state, error, more) = match &came_to {
            CameTo::Starting => (ServerState::Starting, None, false),
            CameTo::Ready => (ServerState::Connected, None, true),
            CameTo::Failed { reason, .. } if reason.as_deref() == Some("reauthenticationRequired") => {
                (ServerState::NeedsSignIn, None, false)
            }
            // Also of one that has never been signed in to, which only its runtime status tells from the rest.
            CameTo::Failed { why, .. } => (ServerState::Failed, why.clone(), true),
            // Its startup was stopped, so the agent doesn't have it.
            CameTo::Cancelled => (ServerState::Failed, params["error"].as_str().and_then(why), false),
            CameTo::Unknown => (ServerState::Unknown, None, false),
        };
        let report = ToolServerState { error, ..ToolServerState::new(name.clone(), state) };
        self.servers.insert(name.clone(), Server { report, came_to, moved: self.moves });
        if more { Moved::MoreToAsk(self.moves) } else { Moved::Said }
    }

    fn asked_for(&mut self, name: &ServerName) -> Option<Server> {
        let server = self.servers.get_mut(name)?;
        match server.report.state {
            ServerState::Failed | ServerState::NeedsSignIn => {}
            ServerState::Starting | ServerState::Connected | ServerState::Disabled | ServerState::Unknown => {
                return None;
            }
        }
        self.moves += 1;
        let starting = Server {
            report: ToolServerState::new(name.clone(), ServerState::Starting),
            came_to: CameTo::Starting,
            moved: self.moves,
        };
        Some(std::mem::replace(server, starting))
    }

    fn refused(&mut self, name: &ServerName, was: Server) -> bool {
        let Some(server) = self.servers.get_mut(name).filter(|server| server.came_to == CameTo::Starting) else {
            return false;
        };
        *server = was;
        true
    }

    fn answered(&mut self, name: &ServerName, moved: u64, status: &Value) -> bool {
        let Some(server) = self.servers.get_mut(name).filter(|server| server.moved == moved) else { return false };
        let report = &mut server.report;
        if let Some(icons) = status["serverInfo"]["icons"].as_array() {
            report.icons = match status["httpOrigin"].as_str() {
                Some(origin) => ServerIcon::at_origin(icons, origin),
                None => ServerIcon::icons(icons),
            };
        }
        match status["runtimeStatus"].as_str() {
            Some("connected") if status["toolsError"].is_null() => {
                if let Some(tools) = status["tools"].as_object() {
                    report.tools = u32::try_from(tools.len()).ok();
                    report.catalog = ServerTool::collect(
                        tools
                            .iter()
                            .map(|(key, tool)| ServerTool::definition(tool["name"].as_str().unwrap_or(key), tool)),
                    );
                }
                true
            }
            Some("authenticationRequired") => {
                report.state = ServerState::NeedsSignIn;
                report.error = None;
                true
            }
            _ => !report.icons.is_empty(),
        }
    }

    fn forget(&mut self, gone: &[ServerName]) -> bool {
        let had = self.servers.len();
        self.servers.retain(|name, _| !gone.contains(name));
        self.servers.len() != had
    }

    fn report(&self) -> AgentOutput {
        let servers = self.servers.values().map(|server| server.report.clone());
        AgentOutput::Report(Report::ToolServers { servers: servers.collect() })
    }
}

/// Its line is never kept, since a failed server's `error` can hold its URL with its query, and the body of its reply.
pub(in crate::codex) const STARTUP_MOVED: &str = "mcpServer/startupStatus/updated";

/// A subagent's thread starts the servers again for itself, which says nothing of the agent's.
pub(in crate::codex) async fn moved(shared: &Arc<Shared>, params: &Value, scope: &Scope) {
    let Some(name) = params["name"].as_str().filter(|_| scope.parent.is_none()) else {
        return;
    };
    let name = ServerName::from(name);
    let mut servers = shared.tool_servers.lock().await;
    let moved = servers.moved(&name, params);
    if moved == Moved::NothingNew {
        return;
    }
    shared.run.emit(servers.report()).await;
    drop(servers);
    if let (Moved::MoreToAsk(moved), Some(thread)) = (moved, params["threadId"].as_str()) {
        // On a spawned task, since the answer comes through the loop that calls this.
        tokio::spawn(ask(shared.clone(), thread.to_owned(), name, moved));
    }
}

/// Codex can only be asked to retry every server that failed, as "While an agent runs" in `docs/reference/codex-cli.md`
/// says.
pub(in crate::codex) async fn reload(shared: &Shared, server: &ServerName) -> Result<(), AgentError> {
    let mut servers = shared.tool_servers.lock().await;
    // Before it's asked, since it can say what the server comes to before it answers.
    let was = servers.asked_for(server);
    if was.is_some() {
        shared.run.emit(servers.report()).await;
    }
    drop(servers);
    let reloaded = shared.rpc.ask("config/mcpServer/reload", Value::Null).await;
    if let (Err(_), Some(was)) = (&reloaded, was) {
        let mut servers = shared.tool_servers.lock().await;
        if servers.refused(server, was) {
            shared.run.emit(servers.report()).await;
        }
    }
    reloaded.map(drop)
}

/// Codex says nothing of a server its thread is no longer given.
pub(in crate::codex) async fn dropped(shared: &Shared, gone: &[ServerName]) {
    let mut servers = shared.tool_servers.lock().await;
    if servers.forget(gone) {
        shared.run.emit(servers.report()).await;
    }
}

/// Reported again at each turn, since the hub drops what a run says before its launch is answered, and Codex says each
/// server's startup only once.
pub(in crate::codex) async fn turn_started(shared: &Shared) {
    let servers = shared.tool_servers.lock().await;
    shared.run.emit(servers.report()).await;
}

/// Asked of the one server, since asked of every server, Codex connects to each again.
async fn ask(shared: Arc<Shared>, thread: String, name: ServerName, moved: u64) {
    let params = json!({"threadId":thread,"serverName":name,"detail":"toolsAndAuthOnly"});
    let Ok(answer) = shared.rpc.ask("mcpServerStatus/list", params).await else {
        // Without Codex's words, which can hold what `why` takes out.
        return debug!(name: "codex.tool_server_unsaid", server = %name, "Codex didn't say more of a tool server");
    };
    let Some(status) = answer["data"].as_array().and_then(|all| all.iter().find(|one| one["name"] == name.as_str()))
    else {
        return;
    };
    let mut servers = shared.tool_servers.lock().await;
    if servers.answered(&name, moved, status) {
        shared.run.emit(servers.report()).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(status: &str, reason: Option<&str>) -> (ToolServers, Moved) {
        let mut servers = ToolServers::default();
        let moved = servers.moved(&"docs".into(), &json!({"status":status,"failureReason":reason,"error":"refused"}));
        (servers, moved)
    }

    fn asked(moved: &Moved) -> Option<u64> {
        if let Moved::MoreToAsk(moved) = moved { Some(*moved) } else { None }
    }

    fn kept(servers: &ToolServers) -> (ServerState, Option<&str>, Option<u32>) {
        let server = &servers.servers[&ServerName::from("docs")].report;
        (server.state, server.error.as_deref(), server.tools)
    }

    #[test]
    fn each_startup_is_a_state_and_only_a_failed_one_has_why() {
        let cases = [
            ("starting", None, (ServerState::Starting, None), false),
            ("ready", None, (ServerState::Connected, None), true),
            ("failed", None, (ServerState::Failed, Some("refused")), true),
            ("failed", Some("reauthenticationRequired"), (ServerState::NeedsSignIn, None), false),
            ("cancelled", None, (ServerState::Failed, Some("refused")), false),
            ("resting", None, (ServerState::Unknown, None), false),
        ];

        for (status, reason, (state, why), more) in cases {
            let (servers, moved) = after(status, reason);
            assert_eq!((kept(&servers), asked(&moved).is_some()), ((state, why, None), more), "{status} {reason:?}");
        }
    }

    #[test]
    fn an_answer_says_the_tools_of_one_thats_connected_and_whether_one_that_failed_needs_signing_in_to() {
        let answered = |status, answer: Value| {
            let (mut servers, moved) = after(status, None);
            servers.answered(&"docs".into(), asked(&moved).unwrap(), &answer);
            let (state, why, tools) = kept(&servers);
            (state, why.map(str::to_owned), tools)
        };

        let connected = json!({"runtimeStatus":"connected","tools":{"find":{},"read":{}}});
        assert_eq!(answered("ready", connected), (ServerState::Connected, None, Some(2)));
        let unlisted = json!({"runtimeStatus":"connected","tools":{},"toolsError":"refused"});
        assert_eq!(answered("ready", unlisted), (ServerState::Connected, None, None), "not none, but not known");
        let sign_in = json!({"runtimeStatus":"authenticationRequired","tools":{}});
        assert_eq!(answered("failed", sign_in), (ServerState::NeedsSignIn, None, None));
        let failed = json!({"runtimeStatus":"failed","tools":{}});
        assert_eq!(answered("failed", failed), (ServerState::Failed, Some("refused".into()), None));
    }

    #[test]
    fn a_connected_server_reports_its_own_icon_and_the_definitions_its_agent_can_use() {
        let (mut servers, moved) = after("ready", None);
        let docs = ServerName::from("docs");
        let connected = json!({
            "runtimeStatus":"connected",
            "tools":{
                "qualified_name":{"name":"find","description":"Find a page.","inputSchema":{"properties":{"url":{"type":"string"}}}},
                "read":{}
            },
            "httpOrigin":"https://docs.example.com",
            "httpUrl":"https://docs.example.com?key=private",
            "serverInfo":{"icons":[{"src":"https://docs.example.com/logo.png"}]}
        });
        assert!(servers.answered(&docs, asked(&moved).unwrap(), &connected));
        let report = &servers.servers[&docs].report;
        assert_eq!(report.tools, Some(2));
        assert_eq!(report.catalog[0].name, "find");
        assert_eq!(report.catalog[0].description.as_deref(), Some("Find a page."));
        assert_eq!(report.catalog[0].inputs[0].name, "url");
        assert_eq!(report.catalog[1].name, "read");
        assert_eq!(report.icons[0].src, "https://docs.example.com/logo.png");
        assert!(!serde_json::to_string(report).unwrap().contains("private"));

        servers.moved(&docs, &json!({"status":"failed","error":"unreachable"}));
        assert!(servers.servers[&docs].report.catalog.is_empty());
        assert!(servers.servers[&docs].report.icons.is_empty());
    }

    #[test]
    fn an_answer_of_before_the_server_moved_again_is_dropped() {
        let (mut servers, moved) = after("ready", None);
        servers.moved(&"docs".into(), &json!({"status":"failed","error":"refused"}));

        let connected = json!({"runtimeStatus":"connected","tools":{"find":{}}});
        assert!(!servers.answered(&"docs".into(), asked(&moved).unwrap(), &connected));

        assert_eq!(kept(&servers), (ServerState::Failed, Some("refused"), None));
    }

    #[test]
    fn a_server_tried_again_is_as_it_was_until_it_comes_to_something_else() {
        let docs = ServerName::from("docs");
        let failed = json!({"status":"failed","error":"refused"});
        let (mut servers, moved) = after("failed", None);
        let sign_in = json!({"runtimeStatus":"authenticationRequired","tools":{}});
        servers.answered(&docs, asked(&moved).unwrap(), &sign_in);
        let needs = (ServerState::NeedsSignIn, None, None);

        for again in [json!({"status":"starting"}), failed, json!({"status":"starting"})] {
            assert_eq!(servers.moved(&docs, &again), Moved::NothingNew, "{again}");
            assert_eq!(kept(&servers), needs);
        }
        assert!(servers.asked_for(&docs).is_some());
        assert_eq!(kept(&servers), (ServerState::Starting, None, None), "it's the one asked for");
        assert_eq!(servers.moved(&docs, &json!({"status":"starting"})), Moved::NothingNew, "as it's shown");
        let ready = json!({"status":"ready"});
        let moved = servers.moved(&docs, &ready);
        servers.answered(&docs, asked(&moved).unwrap(), &json!({"runtimeStatus":"connected","tools":{"find":{}}}));
        assert_eq!(servers.moved(&docs, &ready), Moved::NothingNew, "a connected server is left alone");
        assert_eq!(kept(&servers), (ServerState::Connected, None, Some(1)), "with its tools");
        assert!(servers.asked_for(&docs).is_none(), "nor is it starting");
        let elsewise = json!({"status":"failed","error":"unreachable"});
        assert!(asked(&servers.moved(&docs, &elsewise)).is_some());
        assert_eq!(kept(&servers), (ServerState::Failed, Some("unreachable"), None));
    }

    #[test]
    fn a_server_asked_for_is_as_it_was_where_codex_refuses_unless_codex_has_said_what_it_came_to() {
        let docs = ServerName::from("docs");
        let (mut servers, _) = after("failed", None);

        let was = servers.asked_for(&docs).unwrap();
        assert!(servers.refused(&docs, was));
        assert_eq!(kept(&servers), (ServerState::Failed, Some("refused"), None));

        let was = servers.asked_for(&docs).unwrap();
        servers.moved(&docs, &json!({"status":"ready"}));
        assert!(!servers.refused(&docs, was));
        assert_eq!(kept(&servers), (ServerState::Connected, None, None));
    }
}
