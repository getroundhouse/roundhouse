use std::path::Path;

use protocol::capability::settings::Effort;
use protocol::model::{AgentConversationId, AgentKind, ModelName, RunId};
use protocol::worker::AgentSpec;

use crate::conformance::scenario::{Failed, Scenario};

/// The cheapest model, by its full ID, since the CLI answers a chat in plan mode on the alias `haiku` with Sonnet, as
/// `docs/reference/claude-cli.md` says. The scripted model answers to any name, and says it's the one asked for.
pub(super) const MODEL: ModelName = ModelName::named("claude-haiku-5-5");

pub(super) fn spec(
    scenario: &Scenario,
    run: RunId,
    cwd: &Path,
    session: &AgentConversationId,
    resume: bool,
    env: Vec<(String, String)>,
) -> Result<AgentSpec, Failed> {
    let settings = scenario.settings(&crate::claude::description(), MODEL, Effort::Low)?;
    Ok(AgentSpec {
        cli_source: protocol::model::CliSource::Managed,
        chat_id: "conformance".into(),
        run,
        agent: AgentKind::Claude,
        cwd: cwd.to_string_lossy().into_owned(),
        start: if resume {
            protocol::capability::conversation::Start::Resume { conversation: session.clone(), history: Vec::new() }
        } else {
            protocol::capability::conversation::Start::New { conversation: Some(session.clone()) }
        },
        settings,
        env,
        tools_token: None,
        chat_questions: false,
        server_forms: false,
        login: None,
        repository: None,
        interaction: protocol::model::InteractionMode::Typing,
        browser: false,
        computer: false,
        codex_apps: false,
    })
}

/// How Claude names the folder it keeps a project's conversations in.
pub(super) fn project_folder(path: &str) -> String {
    path.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}
