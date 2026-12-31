use std::sync::Arc;

use protocol::capability::conversation::{HistoryItem, Start};
use protocol::event::EventBody;
use protocol::model::ChatId;
use protocol::worker::AgentSpec;
use serde_json::{Value, json};
use tokio::time::Instant;

use super::running::Shared;
use super::state::ThreadId;
use crate::jsonrpc::{REPLY_WAIT, RpcReply};
use crate::registry::Launch;
use crate::{AgentError, AgentOptions, ToolServers};

pub(super) const ARGS: [&str; 10] = [
    "app-server",
    "--stdio",
    "-c",
    "features.memories=false",
    "-c",
    "features.goals=true",
    "-c",
    "features.default_mode_request_user_input=true",
    // Codex warns of an under-development feature, such as the one above, in every thread. It's Roundhouse's choice,
    // so the warning tells the person nothing they can act on.
    "-c",
    "suppress_unstable_features_warning=true",
];

/// Codex connects `codex_apps` from the machine's local Codex login even when a launch uses a custom provider,
/// so hub-held logins keep apps off rather than leaking another account's connectors.
pub(super) fn allow_apps(spec: &AgentSpec, options: &AgentOptions, purpose: Purpose<'_>) -> bool {
    matches!(purpose, Purpose::Agent) && spec.codex_apps && options.login.is_none()
}

pub(super) fn arguments(options: &AgentOptions, allow_apps: bool) -> Vec<&'static str> {
    let mut args = ARGS.to_vec();
    if !allow_apps {
        args.extend(["-c", "features.apps=false"]);
    }
    if options.questions.enabled() {
        args.extend(["-c", "tools.experimental_request_user_input.enabled=false"]);
    }
    args
}

pub(super) async fn initialize(shared: &Shared, server_forms: bool) -> Result<(), AgentError> {
    let by = Instant::now() + REPLY_WAIT;
    let mut params = json!({
        "clientInfo":{"name":"roundhouse","version":env!("CARGO_PKG_VERSION")},
        "capabilities":{"experimentalApi":true,"optOutNotificationMethods":super::notifications::UNUSED}
    });
    if server_forms {
        params["capabilities"]["extensions"] = json!({"openai/standard-form-input":{}});
    }
    shared.rpc.ask_by(by, "initialize", params).await?;
    shared.rpc.write_by(by, &json!({"method":"initialized"})).await
}

/// Asks for something a start needs. One limit covers sending it and waiting for its answer, so a Codex that stops
/// reading can't hold the start up. The start fails if it isn't met, which ends the process.
pub(super) async fn ask(shared: &Shared, method: &str, params: Value) -> RpcReply {
    shared.rpc.ask_by(Instant::now() + REPLY_WAIT, method, params).await
}

/// What a thread is started or resumed with, but for its settings, which change as it runs.
#[derive(Clone)]
pub(super) struct Opened {
    pub(super) chat_id: ChatId,
    pub(super) cwd: String,
    pub(super) uses_plan: bool,
    pub(super) allow_apps: bool,
    pub(super) server_forms: bool,
    pub(super) instructions: Option<String>,
    pub(super) tools: Option<ToolServers>,
    pub(super) required_environment: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Purpose<'a> {
    Agent,
    /// Naming a task, told how in place of Codex's built-in instructions.
    Title(&'a str),
}

fn opening(spec: &AgentSpec, options: &AgentOptions, purpose: Purpose<'_>) -> Opened {
    let uses_plan = options.login.is_some();
    let instructions = match purpose {
        Purpose::Agent => options.instructions.as_ref().map(|told| {
            let mut text = told.text.clone();
            if uses_plan {
                text.push_str(
                    "\n\nNative Codex subagents are unavailable with this ChatGPT sign-in. For an independent review, \
                     start and follow another Codex chat in this workspace using the Roundhouse tools.",
                );
            }
            text
        }),
        Purpose::Title(instructions) => Some(instructions.to_owned()),
    };
    Opened {
        chat_id: spec.chat_id.clone(),
        cwd: spec.cwd.clone(),
        uses_plan,
        server_forms: spec.server_forms,
        allow_apps: allow_apps(spec, options, purpose),
        instructions,
        tools: options.tools.clone(),
        required_environment: options.required_environment.clone(),
    }
}

pub(super) async fn conversation(
    shared: &Arc<Shared>,
    spec: &AgentSpec,
    options: &AgentOptions,
    purpose: Purpose<'_>,
) -> Result<(), AgentError> {
    let settings = shared.state.lock().settings.clone();
    let opened = opening(spec, options, purpose);
    let (response, recovered) = open_thread(shared, spec, &opened, &settings, purpose).await?;
    check_provider(&opened, &response)?;
    let id =
        response["thread"]["id"].as_str().ok_or_else(|| AgentError::Refused("Codex returned no thread ID".into()))?;
    let history = if let Start::Handoff { history, .. } = &spec.start { history } else { &recovered };
    if !history.is_empty() {
        let params = json!({"threadId": id, "items": super::history::items(history)});
        ask(shared, "thread/inject_items", params).await?;
    }
    shared.questions.opened_thread(id);
    shared.state.lock().thread = Some(ThreadId(id.into()));
    *shared.opened.lock() = Some(opened);
    let opened = EventBody::AgentInit {
        launch_only: true,
        recovered: !recovered.is_empty(),
        agent_conversation_id: Some(id.into()),
        model: response["model"].as_str().map(str::to_owned),
        cwd: Some(spec.cwd.clone()),
        mode: Some(settings.mode),
        agent_version: None,
    };
    tell(shared, |shared| async move { shared.run.event(opened, None).await }).await;
    tell(shared, |shared| async move { super::execution::report(&shared).await }).await;
    Ok(())
}

/// Sends one thing the start has to say. With no room for it, it keeps its place in the output and is left to finish by
/// itself, which it does once it's read or its reader goes. The start would otherwise hold back what can end the
/// process for as long as nobody reads.
async fn tell<T>(shared: &Arc<Shared>, telling: impl FnOnce(Arc<Shared>) -> T)
where
    T: Future<Output = ()> + Send + 'static,
{
    drop(crate::unattended::begin(telling(shared.clone())).await);
}

async fn open_thread(
    shared: &Arc<Shared>,
    spec: &AgentSpec,
    opened: &Opened,
    settings: &Launch,
    purpose: Purpose<'_>,
) -> Result<(Value, Vec<HistoryItem>), AgentError> {
    let mut recovered = Vec::new();
    let start = async || {
        let mut params = configuration(opened, settings);
        match purpose {
            Purpose::Agent if opened.server_forms => params["threadSource"] = json!("user"),
            Purpose::Agent => {}
            Purpose::Title(instructions) => {
                params["ephemeral"] = json!(true);
                title_configuration(shared, &mut params, instructions).await?;
            }
        }
        ask(shared, "thread/start", params).await
    };
    let response = match &spec.start {
        Start::New { conversation: None } | Start::Handoff { conversation: None, .. } => start().await?,
        Start::Resume { conversation, history } => {
            let mut params = configuration(opened, settings);
            params["threadId"] = json!(conversation);
            params["excludeTurns"] = json!(true);
            let resumed = match super::goals::before_resume(shared, conversation.as_str()).await {
                Ok(()) => ask(shared, "thread/resume", params).await,
                Err(error) => Err(error),
            };
            match resumed {
                Ok(response) => response,
                Err(AgentError::Refused(message))
                    if message.contains("no rollout found") || message.contains("thread not found") =>
                {
                    let notice = crate::recovery::conversation_missing("Codex", history);
                    tell(shared, |shared| async move { shared.run.event(notice, None).await }).await;
                    tell(shared, |shared| async move { super::goals::forget_missing_thread(&shared).await }).await;
                    recovered.clone_from(history);
                    start().await?
                }
                Err(error) => return Err(error),
            }
        }
        Start::New { conversation: Some(_) }
        | Start::Handoff { conversation: Some(_), .. }
        | Start::Fork { .. }
        | Start::Import { .. } => {
            return Err(AgentError::Refused("Codex cannot start that conversation".into()));
        }
    };
    Ok((response, recovered))
}

pub(super) fn check_provider(opened: &Opened, response: &Value) -> Result<(), AgentError> {
    if opened.uses_plan && response["modelProvider"].as_str() != Some(super::credential::PROVIDER) {
        return Err(AgentError::Refused("Codex didn't select the ChatGPT plan for this chat".into()));
    }
    Ok(())
}

pub(super) fn service_tier(settings: &Launch) -> &str {
    if settings.speed.is_standard() { "default" } else { settings.speed.id().unwrap_or("default") }
}

pub(super) fn configuration(opened: &Opened, settings: &Launch) -> Value {
    let plan = settings.mode.plan;
    let mut config = json!({"features.memories":false,"features.goals":true,"features.default_mode_request_user_input":true,
        "features.mcp_2026_07_28":opened.server_forms,
        "model_reasoning_summary":"auto"});
    if !opened.allow_apps {
        config["features.apps"] = json!(false);
    }
    if let Some(level) = settings.effort.as_str() {
        config["model_reasoning_effort"] = json!(level);
    }
    // Codex adds what's in `set` after its policy's filters, which can drop a variable whose name has `KEY` in it, or
    // all but a few, and merges these into the person's `set`.
    for (name, value) in &opened.required_environment {
        config[format!("shell_environment_policy.set.{name}")] = json!(value);
    }
    if let Some(tools) = &opened.tools {
        // Codex can use a project server's 2025 stream even when it uses 2026 for Roundhouse.
        config["features.mcp_tool_list_changed"] = json!(true);
        for (name, url, authorization) in tools.with_authorization() {
            config[format!("mcp_servers.{name}")] = json!({"url":url,"http_headers":{"Authorization":authorization}});
        }
    }
    let mut params = json!({"cwd":opened.cwd,"model":settings.model.as_str(),
        "serviceTier": service_tier(settings),
        "approvalPolicy":if plan { "on-request" } else { "never" },
        "sandbox":if plan { "read-only" } else { "danger-full-access" },
        "developerInstructions":opened.instructions,"config":config,"experimentalRawEvents":false});
    if opened.uses_plan {
        params["modelProvider"] = json!(super::credential::PROVIDER);
        // ChatGPT plan requests can reject a subagent's report on every subsequent turn (#4140).
        // An explicit V2 setting overrides agents.enabled, and the model can select V2 on its own.
        params["config"]["agents.enabled"] = json!(false);
        params["config"]["features.multi_agent_v2"] = json!(false);
    }
    params
}

/// Codex merges config overrides into the person's tables, so an empty `mcp_servers` would leave their servers on, and
/// each is turned off by name.
async fn title_configuration(shared: &Shared, params: &mut Value, instructions: &str) -> Result<(), AgentError> {
    let native = ask(shared, "config/read", json!({"cwd":params["cwd"],"includeLayers":false})).await?;
    let mut servers = serde_json::Map::new();
    if let Some(configured) = native["config"]["mcp_servers"].as_object() {
        for name in configured.keys() {
            servers.insert(name.clone(), json!({"enabled":false}));
        }
    }
    params["baseInstructions"] = json!(instructions);
    params["approvalPolicy"] = json!("never");
    params["sandbox"] = json!("read-only");
    params["config"]["mcp_servers"] = Value::Object(servers);
    params["config"]["features.goals"] = json!(false);
    params["config"]["features.plugins"] = json!(false);
    params["config"]["features.hooks"] = json!(false);
    params["config"]["features.apps"] = json!(false);
    // A title has no use for these. Codex still offers their tools with them off, but refuses a call to one, and
    // `read_title` ends a title that asks a question anyway.
    params["config"]["features.default_mode_request_user_input"] = json!(false);
    params["config"]["features.multi_agent"] = json!(false);
    params["config"]["features.browser_use"] = json!(false);
    params["config"]["features.in_app_browser"] = json!(false);
    params["config"]["features.computer_use"] = json!(false);
    params["config"]["features.image_generation"] = json!(false);
    params["config"]["web_search"] = json!("disabled");
    params["config"]["project_doc_max_bytes"] = json!(0);
    params["config"]["model_reasoning_summary"] = json!("none");
    Ok(())
}

#[test]
fn opening_resuming_and_starting_turns_always_set_or_clear_the_tier() {
    use protocol::capability::settings::{Effort, Speed};
    use protocol::model::ModelName;

    let opened = Opened {
        chat_id: "chat".into(),
        cwd: "/work".into(),
        uses_plan: false,
        allow_apps: false,
        server_forms: false,
        instructions: None,
        tools: None,
        required_environment: Vec::new(),
    };
    let thread = super::state::ThreadId("thread".into());
    for (speed, id) in [
        (Speed::from("priority".to_owned()), "priority"),
        (Speed::Standard, "default"),
        (Speed::from("new-tier".to_owned()), "new-tier"),
    ] {
        let launch = Launch {
            speed,
            model: ModelName::named("orchard"),
            effort: Effort::High,
            mode: super::claims::full_access(),
        };
        assert_eq!(configuration(&opened, &launch)["serviceTier"], id);
        assert_eq!(super::turn::settings_for(&thread, &launch)["serviceTier"], id);
    }
}
