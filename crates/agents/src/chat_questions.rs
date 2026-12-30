//! Discovery can precede the launch reply. Give the worker and the adapter the same decision before starting
//! the CLI. Only a call from the main conversation can carry that run's authority to open or withdraw a question.

use std::collections::HashSet;
use std::sync::{Arc, OnceLock};

use parking_lot::Mutex;
use protocol::capability::{Capabilities, Claimed};
use protocol::mcp::{Headers, Request, Said, call_of};
use protocol::model::{AgentKind, RunId, ToolUseId};
use protocol::worker::AgentSpec;
use serde_json::{Map, Value};

#[derive(Clone, Debug, Default)]
pub struct ChatQuestions(Option<Arc<Launch>>);

#[derive(Debug)]
struct Launch {
    run: RunId,
    main: Main,
}

#[derive(Debug)]
enum Main {
    Codex(OnceLock<String>),
    Antigravity(OnceLock<String>),
    Claude(Mutex<HashSet<ToolUseId>>),
}

impl ChatQuestions {
    pub fn for_launch(spec: &AgentSpec) -> Self {
        if !spec.chat_questions || spec.tools_token.is_none() {
            return Self::default();
        }
        let main = match spec.agent {
            AgentKind::Codex => Main::Codex(OnceLock::new()),
            AgentKind::Claude => Main::Claude(Mutex::default()),
            AgentKind::Antigravity => Main::Antigravity(OnceLock::new()),
            AgentKind::Unknown => return Self::default(),
        };
        Self(Some(Arc::new(Launch { run: spec.run, main })))
    }

    pub(crate) fn enabled(&self) -> bool {
        self.0.is_some()
    }

    pub(crate) fn claims(&self, mut claims: Capabilities) -> Capabilities {
        claims.asking.chat_questions = self.enabled().then_some(Claimed {});
        claims
    }

    pub(crate) fn opened_thread(&self, id: &str) {
        if let Some(Main::Codex(thread) | Main::Antigravity(thread)) = self.0.as_ref().map(|launch| &launch.main) {
            let _ = thread.set(id.to_owned());
        }
    }

    pub(crate) fn checked_call(&self, id: ToolUseId) -> bool {
        let Some(Main::Claude(calls)) = self.0.as_ref().map(|launch| &launch.main) else { return false };
        calls.lock().insert(id)
    }

    /// A call refused by a permission check after our hook never reached the server.
    pub(crate) fn turn_ended(&self) {
        if let Some(Main::Claude(calls)) = self.0.as_ref().map(|launch| &launch.main) {
            calls.lock().clear();
        }
    }

    pub fn for_request(&self, headers: &Headers, body: &[u8]) -> Option<RunId> {
        let launch = self.0.as_ref()?;
        if let Said::Value(name) = &headers.name
            && !protocol::worker::is_question_tool(name)
        {
            return None;
        }
        let request = Request::read(headers, body).ok()?;
        match request.method.as_str() {
            "tools/list" => Some(launch.run),
            "tools/call"
                if protocol::worker::is_question_tool(request.params.get("name")?.as_str()?)
                    && launch.main.verified(&request.params) =>
            {
                Some(launch.run)
            }
            _ => None,
        }
    }
}

impl Main {
    fn verified(&self, params: &Map<String, Value>) -> bool {
        match self {
            Self::Codex(thread) => thread.get().is_some_and(|id| {
                !id.is_empty() && params.get("_meta").and_then(|meta| meta["threadId"].as_str()) == Some(id.as_str())
            }),
            Self::Antigravity(conversation) => conversation.get().is_some_and(|id| {
                !id.is_empty()
                    && params.get("_meta").is_some_and(|meta| {
                        meta["antigravity.google/conversation_id"].as_str() == Some(id.as_str())
                            && meta["antigravity.google/root_conversation_id"].as_str() == Some(id.as_str())
                    })
            }),
            Self::Claude(calls) => call_of(params).is_some_and(|id| calls.lock().remove(&id)),
        }
    }
}

#[cfg(test)]
mod tests {
    use protocol::capability::asking::Capability;
    use protocol::capability::conversation::Start;
    use protocol::fixtures::mcp::{body, headers, offering_tasks, said};
    use protocol::worker::{ASK_QUESTION, ToolsToken, WITHDRAW_QUESTION};
    use serde_json::json;

    use super::*;

    fn launch(agent: AgentKind) -> AgentSpec {
        AgentSpec {
            cli_source: protocol::model::CliSource::Managed,
            chat_id: "chat".into(),
            run: RunId::new(4),
            agent,
            cwd: "/work".into(),
            start: Start::New { conversation: None },
            settings: protocol::capability::settings::Settings::default(),
            env: vec![],
            tools_token: Some(ToolsToken::new("private")),
            chat_questions: true,
            server_forms: false,
            login: None,
            repository: None,
            interaction: protocol::model::InteractionMode::Typing,
            browser: false,
            computer: false,
            codex_apps: false,
        }
    }

    fn call(questions: &ChatQuestions, name: &str, meta: &Value) -> Option<RunId> {
        let params = json!({"name":name,"arguments":{"threadId":"main"},"_meta":meta});
        questions.for_request(&said(), &body("tools/call", &params))
    }

    #[test]
    fn chat_questions_require_a_hub_and_a_server_and_preserve_native_request_handling() {
        for agent in AgentKind::ALL {
            let mut spec = launch(agent);
            let listed = |spec: &AgentSpec| {
                let questions = ChatQuestions::for_launch(spec);
                let description = crate::descriptions().into_iter().find(|d| d.kind == agent).unwrap();
                let claims = questions.claims(description.capabilities);
                let run = questions.for_request(&said(), &body("tools/list", &json!({})));
                assert_eq!(claims.has(Capability::ChatQuestions), run.is_some());
                assert!(claims.has(Capability::Questions));
                run
            };
            assert_eq!(listed(&spec), Some(spec.run));
            spec.chat_questions = false;
            assert_eq!(listed(&spec), None);
            spec.chat_questions = true;
            spec.tools_token = None;
            assert_eq!(listed(&spec), None);
        }
        assert!(!ChatQuestions::for_launch(&launch(AgentKind::Unknown)).enabled());
    }

    #[test]
    fn only_the_launching_conversation_can_ask_or_withdraw_even_when_a_child_names_the_same_root() {
        for (agent, main, child) in [
            (AgentKind::Codex, json!({"threadId":"main"}), json!({"threadId":"child","sessionId":"main"})),
            (
                AgentKind::Antigravity,
                json!({"antigravity.google/conversation_id":"main","antigravity.google/root_conversation_id":"main"}),
                json!({"antigravity.google/conversation_id":"nested","antigravity.google/root_conversation_id":"main"}),
            ),
        ] {
            let spec = launch(agent);
            for name in [ASK_QUESTION, WITHDRAW_QUESTION] {
                let questions = ChatQuestions::for_launch(&spec);
                assert_eq!(call(&questions, name, &main), None);
                questions.opened_thread("main");
                assert_eq!(call(&questions, name, &main), Some(spec.run));
                for invalid in [
                    child.clone(),
                    json!({}),
                    json!({"antigravity.google/conversation_id":"main"}),
                    json!({"antigravity.google/root_conversation_id":"other","antigravity.google/conversation_id":"main"}),
                ] {
                    assert_eq!(call(&questions, name, &invalid), None);
                }
            }
        }
    }

    #[test]
    fn claude_needs_a_matching_check_for_each_call_in_the_same_turn() {
        use crate::claude::{Normalizer, Parsed};
        let spec = launch(AgentKind::Claude);
        let questions = ChatQuestions::for_launch(&spec);
        for name in [ASK_QUESTION, WITHDRAW_QUESTION] {
            let mut input = json!({
                "tool_use_id":"toolu_1", "hook_event_name":"PreToolUse",
                "tool_name":format!("mcp__roundhouse__{name}"),"agent_type":"primary"
            });
            let check = |input: &Value| {
                let event = json!({"type":"control_request","request_id":"a","request":{
                    "subtype":"hook_callback","callback_id":"roundhouse-question","input":input,"tool_use_id":"toolu_1"
                }});
                let Parsed::QuestionCheck { main_call, .. } = Normalizer::default().line(&event.to_string()).parsed
                else {
                    panic!()
                };
                main_call.is_some_and(|id| questions.checked_call(id))
            };
            let request = || {
                questions.for_request(
                    &headers("tools/call", Some(name)),
                    &offering_tasks("tools/call", &json!({"name":name,"arguments":{}})),
                )
            };
            assert_eq!(request(), None);
            assert!(check(&input));
            assert_eq!(call(&questions, name, &json!({"claudecode/toolUseId":"other"})), None);
            assert_eq!(request(), Some(spec.run));
            assert_eq!(request(), None);
            assert!(check(&input));
            questions.turn_ended();
            assert_eq!(request(), None);
            input["agent_id"] = json!("child");
            assert!(!check(&input));
            assert_eq!(request(), None);
            assert!(!check(&json!({})));
        }
    }

    fn configured(kind: AgentKind, resumed: bool, plan: bool, path: &std::path::Path) -> AgentSpec {
        use protocol::capability::settings::Effort;

        let rules = json!([
            {"on":"thread/goal/get","actions":[{"result":{"goal":null}}]},
            {"on":"thread/resume","actions":[{"result":{"thread":{"id":"saved"},"model":"gpt-6-luna"}}]}
        ]);
        std::fs::write(path.join("native-script.json"), rules.to_string()).unwrap();
        let mut spec = launch(kind);
        spec.cwd = path.to_string_lossy().into_owned();
        let description = crate::descriptions().into_iter().find(|d| d.kind == kind).unwrap();
        spec.settings = description.defaults(crate::static_models(kind).as_ref());
        if kind == AgentKind::Codex {
            spec.settings.model = Some(protocol::model::ModelName::named("gpt-6-luna"));
            spec.settings.effort = Some(Effort::Low);
        } else if kind == AgentKind::Antigravity {
            spec.settings.model = Some(protocol::model::ModelName::named("gemini-4-neon"));
            spec.settings.effort = Some(Effort::High);
        }
        if plan {
            spec.settings.mode = Some(description.capabilities.approvals.modes.unwrap().others[0]);
        }
        if resumed {
            spec.start = Start::Resume { conversation: "saved".into(), history: Vec::new() };
        }
        spec
    }

    async fn launched(kind: AgentKind, resumed: bool, plan: bool) {
        use crate::{AgentOptions, BinaryLookup, ToolServers};
        let room = tempfile::tempdir().unwrap();
        let mut spec = configured(kind, resumed, plan, room.path());
        let questions = ChatQuestions::for_launch(&spec);
        let tools = ToolServers {
            token: spec.tools_token.take().unwrap(),
            config: room.path().join("servers.json"),
            tools_url: "http://127.0.0.1:12345/mcp".into(),
            browser_url: None,
            computer: None,
            hubs: Vec::new(),
        };
        let binary = BinaryLookup {
            explicit: Some(env!("CARGO_BIN_FILE_NATIVE_STANDIN_native_standin").into()),
            home: Some(room.path().into()),
            ..BinaryLookup::default()
        };
        let options =
            AgentOptions { binary, questions: questions.clone(), tools: Some(tools), ..AgentOptions::default() };
        let (tx, _rx) = tokio::sync::mpsc::channel(64);
        let run = spec.run;
        let process = crate::spawn(spec, tx, options).await.unwrap();
        assert!(process.capabilities().has(Capability::ChatQuestions));
        assert!(process.capabilities().has(Capability::Questions));
        let log = std::fs::read_to_string(room.path().join("native-requests.jsonl")).unwrap();
        let args = &serde_json::from_str::<Value>(log.lines().next().unwrap()).unwrap()["launch_args"];
        let meta = if kind == AgentKind::Codex {
            assert!(args.as_array().unwrap().contains(&json!("tools.experimental_request_user_input.enabled=false")));
            json!({"threadId":if resumed {"saved"} else {"thread"}})
        } else {
            let dir =
                |flag| args.as_array().unwrap().windows(2).find(|pair| pair[0] == flag).unwrap()[1].as_str().unwrap();
            let path =
                std::path::Path::new(dir("--add-dir")).join(".agents/agents").join(format!("{}.md", dir("--agent")));
            let definition = std::fs::read_to_string(path).unwrap();
            assert!(!definition.contains("ask_question"));
            assert!(!definition.contains("call_mcp_tool"));
            assert!(definition.contains("read_file"));
            for tool in
                ["define_subagent", "invoke_subagent", "manage_subagents", "send_message", "swarm", "run_workflow"]
            {
                assert!(!definition.contains(tool), "Antigravity can still delegate through {tool}");
            }
            let id = if resumed { "saved" } else { "session-1" };
            json!({"antigravity.google/conversation_id":id,"antigravity.google/root_conversation_id":id})
        };
        for name in [ASK_QUESTION, WITHDRAW_QUESTION] {
            assert_eq!(call(&questions, name, &meta), Some(run));
        }
        process.stop().await;
    }

    #[tokio::test]
    async fn new_and_resumed_chats_check_the_conversation_returned_by_the_cli_in_both_modes() {
        for kind in [AgentKind::Codex, AgentKind::Antigravity] {
            for resumed in [false, true] {
                for plan in [false, true] {
                    launched(kind, resumed, plan).await;
                }
            }
        }
    }
}
