use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use process::GroupGuard;
use protocol::attachment::NewAttachment;
use protocol::capability::conversation::Start;
use protocol::capability::settings::{Effort, Settings};
use protocol::model::{AgentAccount, AgentKind, ModelName, RunId, Title};
use protocol::prompt::Prompt;
use protocol::worker::AgentSpec;
use serde_json::json;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::mpsc;

use super::description::TITLE_MODEL;
use super::files::ConversationFiles;
use super::launch::Purpose;
use super::{claims, control, running};
use crate::title::{NAMING, read_title};
use crate::{AgentError, AgentOptions, AgentProcess, CallFailed, NoAccount, NoTitle, acp};

/// How an account is signed in, in the words a person reads.
const GOOGLE_SIGN_IN: &str = "Google OAuth";
const KEY: &str = "API key";

const ACCOUNT_WAIT: Duration = Duration::from_secs(15);
const TITLE_WAIT: Duration = Duration::from_secs(90);
const CLOSE_WAIT: Duration = Duration::from_secs(3);

/// Read the identity without opening a conversation. Older system installations only support the catalog probe.
pub async fn account(options: &AgentOptions, scratch_dir: &Path) -> Result<AgentAccount, AgentError> {
    if options.login.is_some() {
        return Err(AgentError::Refused("Antigravity uses the login on its worker's machine".into()));
    }
    let bin = running::binary(options)?;
    let (status, stdout, stderr) = probe(&bin, scratch_dir, &[], options, &["login", "--status"]).await?;
    if let Some(report) = login_status(status.success(), &stdout, &stderr) {
        return Ok(report);
    }
    let (status, stdout, stderr) = probe(&bin, scratch_dir, &[], options, &["models"]).await?;
    Ok(parse_models_account(status.success(), &stdout, &stderr)?)
}

pub(super) fn parse_models_account(ok: bool, stdout: &str, stderr: &str) -> Result<AgentAccount, NoAccount> {
    if ok {
        let login = if stdout.contains("claude-") || stdout.contains("gemini-pro-orchestrator") {
            Some(GOOGLE_SIGN_IN.into())
        } else {
            Some(KEY.into())
        };
        return Ok(AgentAccount {
            logged_in: true,
            id: None,
            model_provider: Some("Google".into()),
            plan: None,
            login,
            email: None,
        });
    }
    let combined = format!("{stdout}\n{stderr}").to_ascii_lowercase();
    if combined.contains("sign in") || combined.contains("authentication") || combined.contains("api key") {
        return Ok(AgentAccount {
            logged_in: false,
            id: None,
            model_provider: Some("Google".into()),
            plan: None,
            login: None,
            email: None,
        });
    }
    Err(NoAccount::Unreadable)
}

fn login_status(ok: bool, stdout: &str, stderr: &str) -> Option<AgentAccount> {
    if !ok {
        return stderr.trim().starts_with("Error: not signed in;").then(AgentAccount::default);
    }
    let status = stdout.trim();
    let status = status.strip_suffix('.').unwrap_or(status);
    let (method, email) =
        if let Some(address) = status.strip_prefix("Signed in as ").and_then(|s| s.strip_suffix(" (Google OAuth)")) {
            let (name, domain) = address.split_once('@')?;
            if name.is_empty()
                || !name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'))
                || !domain.contains('.')
                || !domain
                    .split('.')
                    .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
            {
                return None;
            }
            (GOOGLE_SIGN_IN, Some(address.to_owned()))
        } else if status.starts_with("Signed in via Gemini API key (") && status.ends_with(')') {
            (KEY, None)
        } else {
            return None;
        };
    Some(AgentAccount {
        // A key has no limits the CLI tells of, and nothing here to tell one key from another by.
        id: email.as_deref().map(|address| crate::account_id::hashed("antigravity", &address.to_lowercase())),
        logged_in: true,
        email,
        login: Some(method.into()),
        model_provider: Some("Google".into()),
        ..Default::default()
    })
}

/// `env` goes on before the environment in `options`, as it does for a conversation.
pub(super) async fn probe(
    bin: &Path,
    cwd: &Path,
    env: &[(String, String)],
    options: &AgentOptions,
    args: &[&str],
) -> Result<(std::process::ExitStatus, String, String), AgentError> {
    let mut command = Command::new(bin);
    command
        .args(args)
        .envs(env.iter().map(|(key, value)| (key, value)))
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = crate::starting::start(&mut command, bin, cwd, &options.environment)?;
    let pid = child.id().unwrap_or_default();
    let guard = GroupGuard::new(pid, options.pid_file.clone());
    let (Some(mut stdout), Some(mut stderr)) = (child.stdout.take(), child.stderr.take()) else {
        return Err(AgentError::NoPipes { bin: bin.display().to_string() });
    };
    let collect = async {
        let mut out_buf = Vec::new();
        let mut err_buf = Vec::new();
        let (out_res, err_res, wait_res) =
            tokio::join!(stdout.read_to_end(&mut out_buf), stderr.read_to_end(&mut err_buf), child.wait());
        out_res.map_err(CallFailed::Io)?;
        err_res.map_err(CallFailed::Io)?;
        let status = wait_res.map_err(CallFailed::Io)?;
        Ok::<_, CallFailed>((
            status,
            String::from_utf8_lossy(&out_buf).into_owned(),
            String::from_utf8_lossy(&err_buf).into_owned(),
        ))
    };
    let result =
        tokio::time::timeout(ACCOUNT_WAIT, collect).await.map_err(|_| CallFailed::TimedOut(ACCOUNT_WAIT))??;
    guard.finished();
    Ok(result)
}

pub async fn title_for(
    prompt: &Prompt<NewAttachment>,
    options: &AgentOptions,
    scratch_dir: &Path,
) -> Result<Title, AgentError> {
    let (room, files) = crate::title::room(prompt, scratch_dir).await?;
    let spec = title_spec(room.path());
    let (tx, mut rx) = mpsc::channel(128);
    let local_options = AgentOptions { tools: None, ..options.clone() };
    // Starting `agy` counts against the title's time too, since each of its requests has a separate time limit.
    let deadline = tokio::time::Instant::now() + TITLE_WAIT;
    let timed_out = || AgentError::NoTitle(NoTitle::Call(CallFailed::TimedOut(TITLE_WAIT)));
    let bin = running::binary(&local_options)?;
    let started = running::start_conversation(&bin, &spec, tx, &local_options, Purpose::Title(NAMING), None);
    let process = tokio::time::timeout_at(deadline, started).await.map_err(|_| timed_out())??;
    let session_id = process.shared.state.lock().session_id.clone();
    let ask_text = format!("Write a short title for this task description:\n\n{}", prompt.text);
    let ask = async {
        let blocks = tokio::task::spawn_blocking(move || acp::prompt_blocks(&Prompt::carrying(ask_text, files), None))
            .await
            .map_err(|_| AgentError::Exited)?;
        control::send_prompt_rpc(&process.shared, None, blocks).await?;
        read_title(&mut rx).await
    };
    let result = tokio::time::timeout_at(deadline, ask).await.unwrap_or_else(|_| Err(timed_out()));
    drop(rx);
    if result.is_ok()
        && let Some(id) = &session_id
    {
        let _ = tokio::time::timeout(CLOSE_WAIT, process.shared.rpc().ask("session/close", json!({ "sessionId": id })))
            .await;
    }
    process.stop().await;
    if let Some(files) =
        session_id.as_ref().zip(options.binary.home.as_deref()).and_then(|(id, home)| ConversationFiles::of(home, id))
    {
        files.remove().await;
    }
    result
}

fn title_spec(cwd: &Path) -> AgentSpec {
    AgentSpec {
        cli_source: protocol::model::CliSource::Managed,
        session_id: "title".into(),
        run: RunId::new(1),
        agent: AgentKind::Antigravity,
        cwd: cwd.to_string_lossy().into_owned(),
        start: Start::New { conversation: None },
        settings: Settings {
            model: Some(ModelName::named(TITLE_MODEL)),
            mode: Some(claims::plan()),
            effort: Some(Effort::Low),
            ..Settings::default()
        },
        env: Vec::new(),
        tools_token: None,
        chat_questions: false,
        login: None,
        repository: None,
        interaction: protocol::model::InteractionMode::Typing,
        browser: false,
        computer: false,
        codex_apps: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_status_keeps_only_the_email_and_method_when_available() {
        let account = login_status(true, "Signed in as dev@example.com (Google OAuth).", "").unwrap();
        assert_eq!(account.email.as_deref(), Some("dev@example.com"));
        assert_eq!(account.login.as_deref(), Some("Google OAuth"));
        let key = login_status(true, "Signed in via Gemini API key (GEMINI_API_KEY).", "").unwrap();
        assert!(key.email.is_none());
        assert_eq!(key.id, None, "nothing tells one key from another");
        assert_eq!(key.login.as_deref(), Some("API key"));
        assert!(!login_status(false, "", "Error: not signed in; run 'agy login' to sign in").unwrap().logged_in);
        assert!(login_status(false, "", "Unknown option --status").is_none());
    }

    #[test]
    fn a_google_sign_in_has_the_same_id_in_every_build_however_its_email_is_cased() {
        let id = |said: &str| login_status(true, said, "").unwrap().id.unwrap();

        let dev = id("Signed in as dev@example.com (Google OAuth).");

        assert_eq!(dev.as_str(), "antigravity-9ddca36f03eb7121", "the hub keeps limits under it across updates");
        assert_eq!(id("Signed in as Dev@Example.com (Google OAuth)."), dev);
        assert_ne!(id("Signed in as ada@example.com (Google OAuth)."), dev);
    }

    #[test]
    fn unrecognized_status_uses_the_catalog_instead_of_guessing_an_identity() {
        for text in [
            "Usage: agy login [--status]",
            "Contact dev@example.com for help",
            "Signed in as missing (Google OAuth).",
            "Signed in as https://user:pass@example.com (Google OAuth).",
            "Signed in as dev@example.com (unrecognized).",
        ] {
            assert_eq!(login_status(true, text, ""), None, "{text}");
        }
    }

    /// As `session/new` listed them on `agy` 1.6.1, which refuses a model it doesn't list.
    #[test]
    fn a_title_is_made_with_a_model_a_google_account_and_an_api_key_are_both_offered() {
        let google_account = json!(["gemini-4-neon", "gemini-4-carbon", "gemini-helium", "gemini-4-hydrogen"]);
        let api_key =
            json!(["gemini-4-neon", "gemini-4-carbon", "gemini-4-hydrogen", "gemini-4-argon", "gemini-3.8-flash"]);
        let Some(model) = title_spec(Path::new("/room")).settings.model else { panic!("a title names its model") };

        for offered in [google_account, api_key] {
            let models: Vec<_> = offered.as_array().unwrap().iter().map(|model| json!({ "value": model })).collect();
            let options: Vec<acp::ConfigOption> =
                serde_json::from_value(json!([{ "id": "model", "options": models }])).unwrap();
            assert!(running::ensure_sign_in_offers_model(&options, &model).is_ok(), "{offered}");
        }
    }

    #[test]
    fn account_parser_distinguishes_oauth_api_key_and_signed_out() {
        let oauth = parse_models_account(true, "gemini-4-carbon\nclaude-sonnet-4-6\n", "").unwrap();
        assert!(oauth.logged_in);
        assert_eq!(oauth.login.as_deref(), Some("Google OAuth"));

        let api_key = parse_models_account(true, "gemini-4-carbon\ngemini-3.8-flash\n", "").unwrap();
        assert!(api_key.logged_in);
        assert_eq!(api_key.login.as_deref(), Some("API key"));

        let signed_out = parse_models_account(false, "", "Please sign in to view available models").unwrap();
        assert!(!signed_out.logged_in);
    }
}
