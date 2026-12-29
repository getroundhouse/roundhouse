use agents::AgentOptions;
use protocol::attachment::NewAttachment;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AgentAccount, AgentKind, AgentLogin, CliSource};
use protocol::prompt::Prompt;
use protocol::worker::TitleReply;

use super::super::State;

/// Gives up once the worker is stopping, which ends the call, so a title nobody will see can't keep it running.
pub(crate) async fn title_for(
    state: &State,
    agent: AgentKind,
    cli_source: CliSource,
    prompt: &Prompt<NewAttachment>,
    login: Option<AgentLogin>,
) -> Result<TitleReply, ApiError> {
    let options = one_off(state, agent, cli_source, "title", login).await?;
    let title = agents::title_for(agent, prompt, &options, &state.config.scratch_dir);
    let title = until_stopping(state, title).await?;
    Ok(TitleReply { title: title?.to_string() })
}

pub(crate) async fn check_title(
    state: &State,
    request: protocol::worker::one_off::CheckTitle,
) -> Result<TitleReply, ApiError> {
    let options = one_off(state, request.selection.agent, request.cli_source, "title", request.login).await?;
    let check = agents::check_title(
        request.selection,
        request.instructions,
        request.context,
        &options,
        &state.config.scratch_dir,
    );
    Ok(TitleReply { title: until_stopping(state, check).await?? })
}

pub(crate) async fn account_for(
    state: &State,
    agent: AgentKind,
    cli_source: CliSource,
    login: Option<AgentLogin>,
) -> Result<AgentAccount, ApiError> {
    let options = one_off(state, agent, cli_source, "account", login).await?;
    let account = agents::account(agent, &options, &state.config.scratch_dir);
    Ok(until_stopping(state, account).await??)
}

async fn one_off(
    state: &State,
    agent: AgentKind,
    cli_source: CliSource,
    what: &str,
    login: Option<AgentLogin>,
) -> Result<AgentOptions, ApiError> {
    let cli = until_stopping(state, state.config.prepare_cli(agent, cli_source)).await??;
    Ok(AgentOptions { pid_file: Some(state.call_pid_file(what)), login, ..state.agent_options(cli) })
}

/// Stopping drops the call, which stops what it started, since nobody is left to hear the answer.
async fn until_stopping<T>(state: &State, call: impl Future<Output = T>) -> Result<T, ApiError> {
    let mut stopping = state.stopping.subscribe();
    tokio::select! {
        biased;
        _ = stopping.wait_for(|stopping| *stopping) => {
            Err(ApiError::new(ErrorCode::Worker, "the worker stopped before the agent's CLI answered"))
        }
        answer = call => Ok(answer),
    }
}
