use std::path::Path;

use protocol::capability::approvals::ApprovalMode;
use protocol::capability::conversation::Start;
use protocol::event::EventBody;
use protocol::model::AgentConversationId;
use protocol::worker::AgentSpec;
use serde_json::{Value, json};

use super::files::{ConversationFiles, effective_home};
use super::running::{Shared, effort_str, ensure_sign_in_offers_model, mode_id};
use super::state::TranscriptCursor;
use crate::{AgentError, AgentOptions, acp};

pub(super) const FULL_ACCESS_ARGS: [&str; 3] = ["acp", "--disable-telemetry", "--dangerously-skip-permissions"];
pub(super) const PLAN_ARGS: [&str; 2] = ["acp", "--disable-telemetry"];
const ONE_OFF_ARGS: [&str; 3] = ["acp", "--disable-telemetry", "--include-default-customizations=false"];

#[derive(Clone, Debug)]
pub(super) enum Purpose {
    Agent,
    Title(String),
    Preflight,
}

impl Purpose {
    pub(super) fn args(&self, mode: ApprovalMode) -> &'static [&'static str] {
        match self {
            Purpose::Agent if mode == super::claims::full_access() => &FULL_ACCESS_ARGS,
            Purpose::Agent => &PLAN_ARGS,
            Purpose::Title(_) | Purpose::Preflight => &ONE_OFF_ARGS,
        }
    }
}

pub(super) async fn initialize(shared: &Shared) -> Result<Option<String>, AgentError> {
    let reply = shared.rpc().ask("initialize", acp::initialize_params("roundhouse", env!("CARGO_PKG_VERSION"))).await?;
    Ok(acp::parse_agent_version(&reply))
}

pub(super) async fn conversation(
    shared: &Shared,
    spec: &AgentSpec,
    options: &AgentOptions,
    agent_version: Option<String>,
) -> Result<(), AgentError> {
    if let Start::Handoff { history, .. } = &spec.start {
        shared.state.lock().history = Some(super::prompting::history_text(history));
    }
    let servers = session_servers(shared);
    let purpose = &shared.context.purpose;
    let told = session_instructions(purpose, options);
    let home = effective_home(&spec.env, options);
    let response = open_session(shared, spec, &servers, told, home).await?;
    let parsed = acp::parse_session_response(&response)
        .ok_or_else(|| AgentError::Failed("Antigravity returned no session ID".into()))?;
    let id = AgentConversationId::from(parsed.session_id);
    options.questions.opened_thread(id.as_str());
    let (transcript, brain_dir) = match (purpose, home.and_then(|dir| ConversationFiles::of(dir, &id))) {
        (Purpose::Agent, Some(files)) => {
            let path = files.transcript();
            let resumed_same = matches!(&spec.start, Start::Resume { conversation, .. } if *conversation == id);
            let offset = if resumed_same { tokio::fs::metadata(&path).await.map_or(0, |meta| meta.len()) } else { 0 };
            (Some(TranscriptCursor::new(path, offset)), Some(files.brain()))
        }
        _ => (None, None),
    };
    {
        let mut state = shared.state.lock();
        state.session_id = Some(id.clone());
        state.transcript = transcript;
        state.brain_dir = brain_dir;
        state.config_options = parsed.config_options;
    }
    apply_initial_settings(shared, &id, matches!(purpose, Purpose::Agent)).await?;
    let (model, mode, recovered) = {
        let state = shared.state.lock();
        let recovered = matches!(spec.start, Start::Resume { .. }) && state.history.is_some();
        (state.model.as_str().to_owned(), state.mode, recovered)
    };
    shared
        .run
        .event(
            EventBody::AgentInit {
                launch_only: true,
                recovered,
                agent_conversation_id: Some(id),
                model: Some(model),
                cwd: Some(spec.cwd.clone()),
                mode: Some(mode),
                agent_version,
            },
            None,
        )
        .await;
    super::execution::report(shared).await;
    Ok(())
}

pub(super) async fn resume_after_swap(
    shared: &Shared,
    id: &AgentConversationId,
    mode: ApprovalMode,
) -> Result<(), AgentError> {
    resume(shared, id).await?;
    let existing_transcript = shared.state.lock().transcript.clone();
    let updated_transcript = match existing_transcript {
        Some(prev) => {
            let offset =
                tokio::fs::metadata(&prev.path).await.map_or(prev.wakeup_floor, |m| m.len().max(prev.wakeup_floor));
            Some(TranscriptCursor::new(prev.path, offset))
        }
        None => None,
    };
    {
        let mut state = shared.state.lock();
        state.process_mode = mode;
        state.transcript = updated_transcript;
    }
    apply_initial_settings(shared, id, matches!(shared.context.purpose, Purpose::Agent)).await
}

/// Resumes the session `id` in the process running now, with the hub's servers as [`Shared::tools`] has them.
pub(super) async fn resume(shared: &Shared, id: &AgentConversationId) -> Result<(), AgentError> {
    let told = session_instructions(&shared.context.purpose, &shared.context.options);
    let mut params = session_params(&shared.context.cwd, &session_servers(shared), told);
    params["sessionId"] = json!(id);
    let response = shared.rpc().ask("session/resume", params).await?;
    let parsed = acp::parse_session_response(&response)
        .ok_or_else(|| AgentError::Failed("Antigravity returned no session ID".into()))?;
    shared.state.lock().config_options = parsed.config_options;
    Ok(())
}

fn session_servers(shared: &Shared) -> Vec<Value> {
    shared.tools.lock().as_ref().map_or_else(Vec::new, acp::mcp_http_servers)
}

fn session_instructions<'a>(purpose: &'a Purpose, options: &'a AgentOptions) -> Option<&'a str> {
    match purpose {
        Purpose::Agent => options.instructions.as_ref().map(|told| told.text.as_str()),
        Purpose::Title(instructions) => Some(instructions),
        Purpose::Preflight => None,
    }
}

fn session_params(cwd: &Path, servers: &[Value], told: Option<&str>) -> Value {
    let mut params = json!({ "cwd": cwd, "mcpServers": servers });
    if let Some(append) = told.filter(|s| !s.is_empty()) {
        params["_meta"] = json!({ "antigravity": { "systemPrompt": { "append": append } } });
    }
    params
}

async fn open_session(
    shared: &Shared,
    spec: &AgentSpec,
    servers: &[Value],
    told: Option<&str>,
    home: Option<&Path>,
) -> Result<Value, AgentError> {
    let rpc = shared.rpc();
    let cwd = Path::new(&spec.cwd);
    match &spec.start {
        Start::New { conversation: None } | Start::Handoff { conversation: None, .. } => {
            new_session(shared, cwd, servers, told).await
        }
        Start::Resume { conversation, history } => {
            let mut params = session_params(cwd, servers, told);
            params["sessionId"] = json!(conversation);
            let resumed = rpc.ask("session/resume", params).await;
            if let Err(error) = &resumed
                && conversation_gone(error, conversation, home).await
            {
                let notice = crate::recovery::conversation_missing("Antigravity", history);
                if !history.is_empty() {
                    shared.state.lock().history = Some(super::prompting::history_text(history));
                }
                shared.run.event(notice, None).await;
                return new_session(shared, cwd, servers, told).await;
            }
            resumed
        }
        Start::New { conversation: Some(_) }
        | Start::Handoff { conversation: Some(_), .. }
        | Start::Fork { .. }
        | Start::Import { .. } => Err(AgentError::Refused("Antigravity cannot start that conversation".into())),
    }
}

/// A server given at `session/new` is saved with the conversation, and no resume drops it, while one a resume gives is
/// dropped by the next resume that leaves it out. So a session starts with none, and a resume gives it `servers`.
async fn new_session(shared: &Shared, cwd: &Path, servers: &[Value], told: Option<&str>) -> Result<Value, AgentError> {
    let rpc = shared.rpc();
    let created = rpc.ask("session/new", session_params(cwd, &[], told)).await?;
    let Some(id) = created["sessionId"].as_str().filter(|_| !servers.is_empty()) else { return Ok(created) };
    let mut params = session_params(cwd, servers, told);
    params["sessionId"] = json!(id);
    rpc.ask("session/resume", params).await
}

/// `agy` gives the same error whether the conversation's file is gone, unreadable or corrupt, so only the file being
/// gone says the conversation is. Without a home to look in, the resume fails rather than lose a conversation.
async fn conversation_gone(error: &AgentError, conversation: &AgentConversationId, home: Option<&Path>) -> bool {
    let AgentError::Failed(message) = error else { return false };
    if !message.starts_with("Failed to read session") {
        return false;
    }
    match home.and_then(|home| ConversationFiles::of(home, conversation)) {
        Some(files) => files.gone().await,
        None => false,
    }
}

async fn apply_initial_settings(
    shared: &Shared,
    id: &AgentConversationId,
    strict_effort: bool,
) -> Result<(), AgentError> {
    let rpc = shared.rpc();
    let (mode, model, effort) = {
        let state = shared.state.lock();
        (state.process_mode, state.model.clone(), state.effort.clone())
    };
    ensure_sign_in_offers_model(&shared.state.lock().config_options, &model)?;
    rpc.ask("session/set_mode", json!({ "sessionId": id, "modeId": mode_id(mode) })).await?;
    let model_reply = rpc
        .ask("session/set_config_option", json!({ "sessionId": id, "configId": "model", "value": model.as_str() }))
        .await?;
    update_options(shared, &model_reply);
    let level = effort_str(&effort)?;
    if let Some(level) = level {
        let (has_thought, offers_level) = {
            let state = shared.state.lock();
            (
                state.config_options.iter().any(|opt| opt.id == "thought_level"),
                acp::config_offers_value(&state.config_options, "thought_level", level),
            )
        };
        if offers_level {
            let reply = rpc
                .ask(
                    "session/set_config_option",
                    json!({ "sessionId": id, "configId": "thought_level", "value": level }),
                )
                .await?;
            update_options(shared, &reply);
        } else if strict_effort && has_thought {
            return Err(AgentError::Refused("This Antigravity model does not offer that effort".into()));
        }
    }
    Ok(())
}

pub(super) fn update_options(shared: &Shared, reply: &Value) {
    if let Some(options) =
        reply.get("configOptions").and_then(|v| serde_json::from_value::<Vec<acp::ConfigOption>>(v.clone()).ok())
    {
        shared.state.lock().config_options = options;
    }
}
