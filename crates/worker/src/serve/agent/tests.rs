use std::path::Path;

use protocol::model::{AgentKind, AgentLogin, CliSource, GithubToken, LoginToken};
use protocol::prompt::ModelSelection;
use protocol::worker::one_off::CheckTitle;
use protocol::worker::{GitCredential, GithubCredential};
use tokio::sync::watch;

use super::super::State;
use super::super::tests::config;
use super::{account_for, check_title};

fn title(cli_source: CliSource, login: Option<AgentLogin>) -> CheckTitle {
    CheckTitle {
        cli_source,
        selection: ModelSelection::execution(&protocol::fixtures::session("title")),
        instructions: "Name this".into(),
        context: "Fix it".into(),
        images: None,
        login,
    }
}

const PROGRAM: &str = env!("CARGO_BIN_FILE_LOGIN_STANDIN_login_standin");

fn login(token: &str) -> AgentLogin {
    AgentLogin { token: LoginToken::new(token) }
}

#[tokio::test]
async fn a_title_and_an_account_read_run_under_their_own_login_and_one_without_is_given_no_token() {
    let dir = tempfile::tempdir().unwrap();
    let cli = dir.path().join(format!("login-cli{}", std::env::consts::EXE_SUFFIX));
    process::testing::install_program(Path::new(PROGRAM), &cli).unwrap();
    std::fs::write(dir.path().join("login-script.json"), r#"{"mode":"record-login"}"#).unwrap();
    let clis = agents_managed::AgentClis::new(None, Some(cli), None, None);
    let state = State::new(super::super::Config { clis, ..config(dir.path()) }, watch::channel(None).1);
    let (claude, managed) = (AgentKind::Claude, CliSource::Managed);

    let account = account_for(&state, claude, managed, Some(login("for-the-account"))).await.unwrap();
    check_title(&state, title(managed, Some(login("for-the-title"))), Vec::new()).await.unwrap();
    account_for(&state, claude, managed, None).await.unwrap();

    assert_eq!((account.logged_in, account.login.as_deref(), account.id), (true, Some("Long-lived token"), None));
    // What the machine's environment holds, as `config` gives it.
    let machine = process::testing::git_environment();
    let own = |name: &str| machine.get(name).map_or("none".to_string(), |value| value.to_string_lossy().into_owned());
    let own = format!("account {} {}", own("CLAUDE_CODE_OAUTH_TOKEN"), own("ANTHROPIC_API_KEY"));
    let ran = std::fs::read_to_string(dir.path().join("ran")).unwrap();
    let ran: Vec<&str> = ran.lines().collect();
    assert_eq!(ran, ["account for-the-account none", "title for-the-title none", own.as_str()]);
}

/// Under the machine's login a call is given none of the credential's files, so it keeps the machine's git config.
#[cfg(unix)]
#[tokio::test]
async fn a_title_and_an_account_read_are_given_the_projects_credential_only_while_it_has_one() {
    let dir = tempfile::tempdir().unwrap();
    let ran = dir.path().join("ran");
    let cli = dir.path().join("claude");
    let records = format!(
        "#!/bin/sh\nprintf '%s %s\\n' \"$1\" \"$(git config --get include.path || echo none)\" >> '{}'\n",
        ran.display()
    );
    process::testing::write_program(&cli, records).unwrap();
    let machine = process::testing::git_environment().put_first_on_path(dir.path()).given();
    let state = State::new(super::super::Config { machine, ..config(dir.path()) }, watch::channel(None).1);
    let account = GitCredential { username: "ada".into(), token: GithubToken::new("made-up"), identity: None };

    // The CLI answers neither, and only what each is given matters.
    for credential in [GithubCredential::Account(account), GithubCredential::MachineLogin] {
        state.git_environment.set(credential).await.unwrap();
        let _unanswered = check_title(&state, title(CliSource::System, None), Vec::new()).await;
        let _unanswered = account_for(&state, AgentKind::Claude, CliSource::System, None).await;
    }

    let files = dir.path().join("state/git-credential/config").display().to_string();
    let expected = format!("-p {files}\nauth {files}\n-p none\nauth none\n");
    assert_eq!(std::fs::read_to_string(ran).unwrap(), expected);
}
