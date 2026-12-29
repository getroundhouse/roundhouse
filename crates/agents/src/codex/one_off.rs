use std::path::{Path, PathBuf};
use std::time::Duration;

use protocol::attachment::NewAttachment;
use protocol::capability::conversation::Start;
use protocol::capability::settings::Settings;
use protocol::model::{AgentAccount, AgentKind, ModelName, RunId, Title};
use protocol::prompt::Prompt;
use protocol::worker::AgentSpec;
use serde_json::json;
use tokio::sync::mpsc;

use super::launch::Purpose;
use super::running;
use crate::title::{NAMING, read_answer};
use crate::{AgentError, AgentOptions, AgentProcess};

/// A small model, which needn't be one a chat is offered, since a one-off call starts no chat.
pub(super) const ONE_OFF_MODEL: ModelName = ModelName::named("gpt-6-luna");

pub async fn account(options: &AgentOptions, scratch_dir: &Path) -> Result<AgentAccount, AgentError> {
    let process = open(options, scratch_dir).await?;
    let response = read_account(&process.shared.rpc).await;
    process.stop().await;
    response
}

pub(super) async fn read_account(rpc: &super::rpc::Rpc) -> Result<AgentAccount, AgentError> {
    let response = rpc.ask("account/read", json!({"refreshToken":false})).await?;
    Ok(parse_account(&response))
}

pub(super) fn parse_account(response: &serde_json::Value) -> AgentAccount {
    let account = &response["account"];
    if !account.is_object() && response["requiresOpenaiAuth"].as_bool() == Some(false) {
        return AgentAccount { logged_in: true, ..Default::default() };
    }
    let email = account["email"].as_str().map(str::to_owned);
    AgentAccount {
        logged_in: account.is_object(),
        id: email.as_ref().map(|email| format!("codex:{email}").into()),
        model_provider: Some("OpenAI".into()),
        plan: account["planType"].as_str().map(str::to_owned),
        login: account["type"].as_str().map(str::to_owned),
        email,
    }
}

/// What it sends unasked goes nowhere, since there's no session to receive it.
pub(super) async fn open(
    options: &AgentOptions,
    cwd: &Path,
) -> Result<std::sync::Arc<running::CodexProcess>, AgentError> {
    let (tx, rx) = mpsc::channel(1);
    drop(rx);
    let settings = crate::registry::on(AgentKind::Codex, ONE_OFF_MODEL)?;
    running::transport(&binary(options)?, cwd, &[], settings, tx, options, false, None).await
}

pub(super) async fn open_uninitialized(
    options: &AgentOptions,
    cwd: &Path,
) -> Result<std::sync::Arc<running::CodexProcess>, AgentError> {
    let (tx, rx) = mpsc::channel(1);
    drop(rx);
    let settings = crate::registry::on(AgentKind::Codex, ONE_OFF_MODEL)?;
    running::open_process(&binary(options)?, cwd, &[], settings, tx, options, false, None).await
}

pub async fn title_for(
    prompt: &Prompt<NewAttachment>,
    options: &AgentOptions,
    scratch_dir: &Path,
) -> Result<Title, AgentError> {
    let answer = title_answer(prompt, options, scratch_dir, None).await?;
    crate::title::tidy(&answer).ok_or_else(|| crate::NoTitle::Empty.into())
}

pub(crate) async fn title_answer(
    prompt: &Prompt<NewAttachment>,
    options: &AgentOptions,
    scratch_dir: &Path,
    check: Option<&crate::title::Check>,
) -> Result<String, AgentError> {
    let (room, files) = crate::title::room(prompt, scratch_dir).await?;
    let model = check.map_or(ONE_OFF_MODEL, |c| c.selection.model.clone());
    let mut settings = Settings { model: Some(model.clone()), ..Settings::default() };
    if let Some(check) = check {
        settings.effort = Some(check.selection.effort.clone());
        settings.speed = Some(check.selection.speed.clone());
    }
    let spec = AgentSpec {
        cli_source: protocol::model::CliSource::Managed,
        session_id: "title".into(),
        run: RunId::new(1),
        agent: AgentKind::Codex,
        cwd: room.path().to_string_lossy().into_owned(),
        start: Start::New { conversation: None },
        settings,
        env: Vec::new(),
        tools_token: None,
        chat_questions: false,
        login: None,
        repository: None,
        interaction: protocol::model::InteractionMode::Typing,
        browser: false,
        computer: false,
        codex_apps: false,
    };
    let (tx, mut rx) = mpsc::channel(128);
    let options = AgentOptions { tools: None, ..options.clone() };
    let process = running::start_conversation(
        &binary(&options)?,
        &spec,
        tx,
        &options,
        Purpose::Title(check.map_or(NAMING, |c| c.instructions)),
        None,
    )
    .await?;
    let response = async {
        let thread = process.shared.state.lock().thread.clone().ok_or(AgentError::Exited)?;
        let effort = check.map_or(Some("low"), |c| c.selection.effort.as_str());
        let tier = check.and_then(|c| c.selection.speed.id()).unwrap_or("default");
        let mut input = vec![json!({"type":"text","text":crate::title::task(&prompt.text, check),"text_elements":[]})];
        input.extend(files.iter().map(|file| json!({"type":"localImage","path":file.path})));
        process
            .shared
            .rpc
            .ask(
                "turn/start",
                json!({"threadId":thread,"input":input,
            "model":model.as_str(),"effort":effort,"serviceTier":tier,"approvalPolicy":"never",
            "sandboxPolicy":{"type":"readOnly"}}),
            )
            .await?;
        read_answer(&mut rx).await
    };
    let result = tokio::time::timeout(Duration::from_secs(90), response).await.unwrap_or(Err(AgentError::NoAnswer));
    drop(rx);
    process.stop().await;
    result
}

fn binary(options: &AgentOptions) -> Result<PathBuf, AgentError> {
    crate::binary::resolve_binary("codex", &[], &options.binary)
        .ok_or_else(|| AgentError::Refused("Could not find the Codex CLI".into()))
}
