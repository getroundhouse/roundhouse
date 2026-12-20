//! The adapter never asks with `mcp_status`, since its answer has each server's `Authorization` header in it, and the
//! hub keeps the CLI's lines.

use std::collections::HashMap;

use protocol::capability::Report;
use protocol::capability::setup::{ListsTools, ServerIcon, ServerName, ServerState, ServerTool, ToolServerState};
use protocol::event::EventBody;
use serde_json::Value;

use super::super::normalize::value_of;

/// The servers being connected to again are by the id of the request that asked, as are the sets being given.
#[derive(Default)]
pub(in crate::claude) struct ToolServers {
    last: Vec<ToolServerState>,
    reconnecting: HashMap<String, ServerName>,
    /// With the servers each set adds.
    setting: HashMap<String, Vec<ServerName>>,
}

impl ToolServers {
    pub(in crate::claude) fn listed(&mut self, servers: Vec<ToolServerState>) -> Report {
        self.last.clone_from(&servers);
        Report::ToolServers { servers }
    }

    /// Reports `server` starting even if the CLI is connected to it, since it lets go of one it is.
    pub(in crate::claude) fn reconnecting(&mut self, request_id: String, server: ServerName) -> Option<Report> {
        let report = self.came_to(server.clone(), ServerState::Starting);
        self.reconnecting.insert(request_id, server);
        report
    }

    /// Reports each server `added` starting, and leaves out each `gone`, as the sets asked by `asked` give them.
    pub(in crate::claude) fn setting(&mut self, asked: &[String], added: &[ServerName], gone: &[ServerName]) -> Report {
        self.setting.extend(asked.iter().map(|request_id| (request_id.clone(), added.to_vec())));
        self.last.retain(|server| !gone.contains(&server.name));
        for name in added {
            if !self.last.iter().any(|server| server.name == *name) {
                self.last.push(starting(name.clone()));
            }
        }
        Report::ToolServers { servers: self.last.clone() }
    }

    pub(in crate::claude) fn unasked(&mut self, request_id: &str) {
        self.reconnecting.remove(request_id);
        self.setting.remove(request_id);
    }

    /// How many tools the server gives isn't known until the next `init` lists them. Why it failed isn't kept, since no
    /// `init` says it, and the CLI's words for it can hold what a server said.
    pub(in crate::claude) fn answered(&mut self, request_id: &str, answer: &Result<Value, String>) -> Option<Report> {
        if let Some(added) = self.setting.remove(request_id) {
            return Some(self.set(&added, answer));
        }
        let name = self.reconnecting.remove(request_id)?;
        self.came_to(name, if answer.is_ok() { ServerState::Connected } else { ServerState::Failed })
    }

    /// A set is answered once the CLI has tried each server it adds: `added` names each, and `errors` has why one
    /// couldn't be connected to. One the set named that it had already is in neither, and is left as it is.
    fn set(&mut self, added: &[ServerName], answer: &Result<Value, String>) -> Report {
        let names = |of: &Value| -> Vec<ServerName> {
            of.as_array().into_iter().flatten().filter_map(Value::as_str).map(ServerName::from).collect()
        };
        match answer {
            Ok(answer) => {
                let failed: Vec<ServerName> =
                    answer["errors"].as_object().into_iter().flatten().map(|(name, _)| name.as_str().into()).collect();
                for name in names(&answer["added"]) {
                    let state = if failed.contains(&name) { ServerState::Failed } else { ServerState::Connected };
                    self.came_to(name, state);
                }
                let removed = names(&answer["removed"]);
                self.last.retain(|server| !removed.contains(&server.name));
            }
            Err(_) => {
                for name in added {
                    self.came_to(name.clone(), ServerState::Failed);
                }
            }
        }
        Report::ToolServers { servers: self.last.clone() }
    }

    /// `None` for a server the CLI never listed.
    fn came_to(&mut self, name: ServerName, state: ServerState) -> Option<Report> {
        let server = self.last.iter_mut().find(|server| server.name == name)?;
        // An init can beat the control response. Keep the tools it already listed in that case.
        if server.state != state {
            *server = ToolServerState::new(name, state);
            if state == ServerState::Connected {
                server.lists_tools = Some(ListsTools::NextTurn);
            }
        }
        Some(Report::ToolServers { servers: self.last.clone() })
    }
}

fn starting(name: ServerName) -> ToolServerState {
    ToolServerState::new(name, ServerState::Starting)
}

/// `None` unless `body` is an `init` that lists them.
pub(in crate::claude) fn said(body: &EventBody, line: &str) -> Option<Vec<ToolServerState>> {
    let EventBody::AgentInit { .. } = body else { return None };
    let init = value_of(line)?;
    let listed: Vec<(&str, &Value)> =
        init["mcp_servers"].as_array()?.iter().filter_map(|server| Some((server["name"].as_str()?, server))).collect();
    let tools = init["tools"].as_array().map(|tools| ListedTools::of(tools, listed.iter().map(|(name, _)| *name)));
    let servers = listed.iter().map(|(name, entry)| {
        let state = state(&entry["status"]);
        let mut report = ToolServerState::new((*name).into(), state);
        if let Some(icons) = entry["serverInfo"]["icons"].as_array().or_else(|| entry["icons"].as_array()) {
            report.icons = ServerIcon::icons(icons);
        }
        if state == ServerState::Connected
            && let Some(names) = tools.as_ref().and_then(|tools| tools.of_server(name))
        {
            report.tools = u32::try_from(names.len()).ok();
            report.catalog = ServerTool::collect(names.iter().map(|tool| ServerTool::named(tool)));
        }
        report
    });
    Some(servers.collect())
}

fn state(status: &Value) -> ServerState {
    match status.as_str() {
        Some("connected") => ServerState::Connected,
        Some("needs-auth") => ServerState::NeedsSignIn,
        Some("failed") => ServerState::Failed,
        Some("pending") => ServerState::Starting,
        Some("disabled") => ServerState::Disabled,
        _ => ServerState::Unknown,
    }
}

struct ListedTools<'a> {
    by_prefix: Vec<(String, Vec<&'a str>)>,
}

impl<'a> ListedTools<'a> {
    /// A tool is the server's whose prefix is the longest its name starts with, since a server `docs__old` has tools
    /// whose names start with the server `docs`'s prefix too.
    fn of(tools: &'a [Value], names: impl Iterator<Item = &'a str>) -> Self {
        let mut by_prefix: Vec<_> = names.map(|name| (prefix(name), Vec::new())).collect();
        for tool in tools.iter().filter_map(Value::as_str) {
            let with = by_prefix.iter_mut().filter(|(prefix, _)| tool.starts_with(prefix.as_str()));
            if let Some((prefix, names)) = with.max_by_key(|(prefix, _)| prefix.len()) {
                names.push(&tool[prefix.len()..]);
            }
        }
        Self { by_prefix }
    }

    /// `None` if another server's tools have names that start the same way.
    fn of_server(&self, name: &str) -> Option<&[&str]> {
        let prefix = prefix(name);
        let mut of_it = self.by_prefix.iter().filter(|(with, _)| *with == prefix);
        match (of_it.next(), of_it.next()) {
            (Some((_, names)), None) => Some(names),
            _ => None,
        }
    }
}

/// The CLI makes each run of `_` in a claude.ai connector's name one, and drops those at either end.
pub(super) fn prefix(name: &str) -> String {
    let mut spelled = spelled(name);
    if name.starts_with("claude.ai ") {
        spelled = spelled.split('_').filter(|part| !part.is_empty()).collect::<Vec<_>>().join("_");
    }
    format!("mcp__{spelled}__")
}

/// One `_` for each UTF-16 unit, since the CLI's regular expression reads those.
pub(super) fn spelled(name: &str) -> String {
    let mut spelled = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
            spelled.push(c);
        } else {
            spelled.extend(std::iter::repeat_n('_', c.len_utf16()));
        }
    }
    spelled
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::claude::normalize::{Normalizer, Parsed};

    fn reported(init: &Value) -> Option<Vec<ToolServerState>> {
        let line = init.to_string();
        let Parsed::Event(body) = Normalizer::default().line(&line).parsed else { panic!("not an event") };
        said(&body, &line)
    }

    fn init(servers: &Value, tools: &[&str]) -> Value {
        json!({"type": "system", "subtype": "init", "session_id": "c", "tools": tools, "mcp_servers": servers})
    }

    fn server(name: &str, status: &str) -> Value {
        json!({"name": name, "status": status, "source": "user"})
    }

    fn is(name: &str, state: ServerState, tools: Option<u32>) -> ToolServerState {
        ToolServerState { tools, ..ToolServerState::new(name.into(), state) }
    }

    #[test]
    fn each_server_init_lists_has_its_status_and_how_many_tools_a_connected_one_gives() {
        let servers = json!([
            server("roundhouse", "connected"),
            server("Docs Site.v2", "connected"),
            server("empty", "connected"),
            server("tickets", "needs-auth"),
            server("gone", "failed"),
            server("slow", "pending"),
            server("off", "disabled"),
            server("later", "resting"),
        ]);
        let tools = ["Bash", "mcp__Docs_Site_v2__find", "mcp__Docs_Site_v2__read", "mcp__roundhouse__propose"];

        assert_eq!(
            reported(&init(&servers, &tools)),
            Some(vec![
                ToolServerState {
                    catalog: [ServerTool::named("propose").unwrap()].into(),
                    ..is("roundhouse", ServerState::Connected, Some(1))
                },
                ToolServerState {
                    catalog: [ServerTool::named("find").unwrap(), ServerTool::named("read").unwrap()].into(),
                    ..is("Docs Site.v2", ServerState::Connected, Some(2))
                },
                is("empty", ServerState::Connected, Some(0)),
                is("tickets", ServerState::NeedsSignIn, None),
                is("gone", ServerState::Failed, None),
                is("slow", ServerState::Starting, None),
                is("off", ServerState::Disabled, None),
                is("later", ServerState::Unknown, None),
            ])
        );
    }

    #[test]
    fn a_connected_server_has_zero_tools_only_when_the_cli_lists_them() {
        let mut line = init(&json!([server("docs", "connected")]), &[]);
        assert_eq!(reported(&line).unwrap()[0].tools, Some(0));
        line.as_object_mut().unwrap().remove("tools");
        assert_eq!(reported(&line).unwrap()[0].tools, None);
    }

    #[test]
    fn without_an_endpoint_only_an_inline_server_icon_can_be_used() {
        let mut docs = server("docs", "connected");
        docs["serverInfo"] = json!({"icons":[
            {"src":"https://docs.example.com/icon.png"},
            {"src":"data:image/png;base64,iVBORw=="}
        ]});
        let servers = reported(&init(&json!([docs]), &[])).unwrap();
        assert_eq!(servers[0].icons.len(), 1);
        assert_eq!(servers[0].icons[0].bytes().unwrap(), b"\x89PNG");
    }

    #[test]
    fn a_tool_counts_for_the_one_server_whose_name_starts_its_name() {
        let connected = |names: &[&str]| json!(names.iter().map(|name| server(name, "connected")).collect::<Vec<_>>());
        let counts = |names: &[&str], tools: &[&str]| -> Vec<Option<u32>> {
            reported(&init(&connected(names), tools)).unwrap().into_iter().map(|server| server.tools).collect()
        };

        let tools = ["mcp__a__b__x", "mcp__a__z", "mcp__a__y"];
        let both = reported(&init(&connected(&["a", "a__b"]), &tools)).unwrap();
        assert_eq!((both[0].tools, both[1].tools), (Some(2), Some(1)));
        assert_eq!(both[0].catalog[0].name, "y");
        assert_eq!(both[0].catalog[1].name, "z");
        assert_eq!(both[1].catalog[0].name, "x");
        assert_eq!(counts(&["a.b", "a b"], &["mcp__a_b__x"]), [None, None], "either's");
        assert_eq!(counts(&["claude.ai  Mail (Work)"], &["mcp__claude_ai_Mail_Work__x"]), [Some(1)]);
        assert_eq!(counts(&["docs \u{1f5c2}"], &["mcp__docs_____x"]), [Some(1)], "an emoji is two UTF-16 units");
    }

    fn after_answer(name: &str, state: ServerState) -> ToolServerState {
        let lists_tools = (state == ServerState::Connected).then_some(ListsTools::NextTurn);
        ToolServerState { lists_tools, ..is(name, state, None) }
    }

    fn asked_for(server: &str, connected: bool) -> [Option<Vec<ToolServerState>>; 2] {
        let mut servers = ToolServers::default();
        servers.listed(vec![is("docs", ServerState::Connected, Some(2)), is("linear", ServerState::Failed, None)]);
        let asked = servers.reconnecting("r".into(), server.into());
        let answer = if connected { Ok(Value::Null) } else { Err("Sign in to it in Settings.".into()) };
        assert_eq!(servers.answered("another", &answer), None, "an answer to something else");
        let answered = servers.answered("r", &answer);
        assert_eq!(servers.answered("r", &answer), None, "only once");
        [asked, answered].map(|report| {
            let Report::ToolServers { servers } = report? else { panic!("another report") };
            Some(servers)
        })
    }

    #[test]
    fn a_server_connected_to_again_is_starting_and_then_what_the_cli_answers_until_the_next_init() {
        let linear = |state| Some(vec![is("docs", ServerState::Connected, Some(2)), after_answer("linear", state)]);

        assert_eq!(asked_for("linear", true), [linear(ServerState::Starting), linear(ServerState::Connected)]);
        assert_eq!(asked_for("linear", false), [linear(ServerState::Starting), linear(ServerState::Failed)]);
        let docs = |state| Some(vec![after_answer("docs", state), is("linear", ServerState::Failed, None)]);
        assert_eq!(asked_for("docs", true), [docs(ServerState::Starting), docs(ServerState::Connected)]);
        assert_eq!(asked_for("docs", false), [docs(ServerState::Starting), docs(ServerState::Failed)], "it's lost");
        assert_eq!(asked_for("nothing", false), [None, None], "a server it doesn't have");
    }

    /// The CLI answers for a server whose tools it can't list as it does for one that works.
    #[test]
    fn how_many_tools_a_server_connected_to_again_has_is_what_an_init_says() {
        let mut servers = ToolServers::default();
        servers.listed(vec![is("docs", ServerState::Connected, Some(14))]);
        servers.reconnecting("r".into(), "docs".into());
        servers.answered("r", &Ok(Value::Null));
        assert_eq!(servers.last, [after_answer("docs", ServerState::Connected)]);

        servers.listed(vec![is("docs", ServerState::Connected, Some(0))]);

        assert_eq!(servers.last, [is("docs", ServerState::Connected, Some(0))]);
        servers.reconnecting("again".into(), "docs".into());
        servers.listed(vec![is("docs", ServerState::Connected, Some(3))]);
        servers.answered("again", &Ok(Value::Null));
        assert_eq!(servers.last, [is("docs", ServerState::Connected, Some(3))]);
    }

    #[test]
    fn an_init_that_lists_none_says_there_are_none_and_one_with_no_list_says_nothing() {
        assert_eq!(reported(&init(&json!([]), &[])), Some(Vec::new()));
        assert_eq!(reported(&json!({"type": "system", "subtype": "init", "session_id": "c"})), None);
    }

    /// The CLI answers once it has tried each server it adds, and one it couldn't connect to is in `errors`.
    #[test]
    fn a_set_reports_what_it_adds_starting_and_then_how_each_came_out() {
        let mut servers = ToolServers::default();
        servers.listed(vec![
            is("Linear", ServerState::Connected, Some(3)),
            is("browser", ServerState::Connected, Some(2)),
        ]);
        let (asked, added) = (["set".to_owned()], ["Sentry".into(), "Runbooks".into()]);

        let Report::ToolServers { servers: starting } = servers.setting(&asked, &added, &["Linear".into()]) else {
            panic!()
        };
        let errors = json!({"Runbooks": "ECONNREFUSED: Unable to connect. Is the computer able to access the url?"});
        let answer = Ok(json!({"added": ["Sentry", "Runbooks"], "removed": [], "errors": errors}));
        let Some(Report::ToolServers { servers: answered }) = servers.answered("set", &answer) else { panic!() };

        let browser = is("browser", ServerState::Connected, Some(2));
        let starting_too =
            [browser.clone(), is("Sentry", ServerState::Starting, None), is("Runbooks", ServerState::Starting, None)];
        assert_eq!(starting, starting_too);
        let came_out =
            [browser, after_answer("Sentry", ServerState::Connected), is("Runbooks", ServerState::Failed, None)];
        assert_eq!(answered, came_out);
        assert_eq!(servers.answered("set", &answer), None, "answered once");
    }

    #[test]
    fn a_set_the_cli_refused_leaves_what_it_adds_failed() {
        let mut servers = ToolServers::default();
        servers.setting(&["set".to_owned()], &["Sentry".into()], &[]);

        let Some(Report::ToolServers { servers }) = servers.answered("set", &Err("no".into())) else { panic!() };

        assert_eq!(servers, [is("Sentry", ServerState::Failed, None)]);
    }
}
