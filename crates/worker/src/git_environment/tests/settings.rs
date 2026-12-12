use std::path::Path;
use std::process::Command;

use process::testing::git;
use process::{Environment, Program};
use protocol::worker::GithubCredential;

use super::super::{CredentialHelper, GitEnvironment, required_environment};
use super::ada;
use crate::testing::given;

fn git_environment(state: &Path, machine: Environment) -> GitEnvironment {
    GitEnvironment::new(state, &CredentialHelper(Program::new("/opt/roundhoused", ["git-credential", "--"])), machine)
}

/// What git run with `given` has for `key`, outside any repository.
pub(super) fn git_config(given: &Environment, key: &str) -> Option<String> {
    let dir = tempfile::tempdir().unwrap();
    let mut command = Command::new(given.resolve("git"));
    command.current_dir(dir.path()).args(["config", "--get", key]);
    given.apply(&mut command);
    let read = command.output().unwrap();
    assert!(read.status.code().is_some_and(|code| code <= 1), "{}", String::from_utf8_lossy(&read.stderr));
    read.status.success().then(|| String::from_utf8(read.stdout).unwrap().trim().to_string())
}

/// The upstream git reads for a branch made with `--no-track`, as Roundhouse makes one, once a plain `git push` run
/// with `given` has pushed it.
fn upstream_once_pushed(given: &Environment) -> String {
    let dir = tempfile::tempdir().unwrap();
    let (remote, work) = (dir.path().join("remote.git"), dir.path().join("work"));
    let (remote, work_path) = (remote.to_str().unwrap(), work.to_str().unwrap());
    git(dir.path(), &["init", "-q", "--bare", remote]);
    git(dir.path(), &["init", "-q", "-b", "main", work_path]);
    git(&work, &["commit", "-q", "--allow-empty", "-m", "first"]);
    git(&work, &["remote", "add", "origin", remote]);
    git(&work, &["switch", "-q", "--no-track", "-c", "aspen"]);

    let mut push = Command::new(given.resolve("git"));
    push.current_dir(&work).args(["push", "-q"]);
    given.apply(&mut push);
    let pushed = push.output().unwrap();

    assert!(pushed.status.success(), "{}", String::from_utf8_lossy(&pushed.stderr));
    git(&work, &["for-each-ref", "--format=%(upstream)", "refs/heads/aspen"])
}

#[tokio::test]
async fn a_plain_push_of_a_branch_with_no_upstream_sets_the_one_it_pushed_to_on_any_login() {
    let state = tempfile::tempdir().unwrap();
    let git_environment = git_environment(state.path(), given());
    let under_the_machines_login = upstream_once_pushed(&git_environment.current());

    git_environment.apply(GithubCredential::Account(ada()), &Ok(())).await.unwrap();

    assert_eq!(under_the_machines_login, "refs/remotes/origin/aspen");
    assert_eq!(upstream_once_pushed(&git_environment.current()), "refs/remotes/origin/aspen", "under an account");
}

#[tokio::test]
async fn git_keeps_the_settings_the_machine_gives_only_under_the_machines_login() {
    let state = tempfile::tempdir().unwrap();
    let machine =
        given().with("GIT_CONFIG_COUNT", "1").with("GIT_CONFIG_KEY_0", "user.name").with("GIT_CONFIG_VALUE_0", "Ada");
    let git_environment = git_environment(state.path(), machine);
    let under_the_machines_login = git_environment.current();

    git_environment.apply(GithubCredential::Account(ada()), &Ok(())).await.unwrap();
    let under_an_account = git_environment.current();

    assert_eq!(git_config(&under_the_machines_login, "user.name").as_deref(), Some("Ada"));
    assert_eq!(git_config(&under_the_machines_login, "push.autoSetupRemote").as_deref(), Some("true"));
    assert_eq!(git_config(&under_an_account, "user.name"), None, "nothing inherited changes how it logs in");
    assert_eq!(git_config(&under_an_account, "push.autoSetupRemote").as_deref(), Some("true"));
}

/// Git refuses to run with a count it can't read.
#[test]
fn a_count_git_cant_read_is_given_one_it_can() {
    let state = tempfile::tempdir().unwrap();
    for count in ["", "many", "-1"] {
        let git_environment = git_environment(state.path(), given().with("GIT_CONFIG_COUNT", count));

        assert_eq!(
            git_config(&git_environment.current(), "push.autoSetupRemote").as_deref(),
            Some("true"),
            "{count:?}"
        );
    }
}

fn pairs(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs.iter().map(|(name, value)| ((*name).to_string(), (*value).to_string())).collect()
}

/// The machine's git settings, then the worker's, and under an account where `gh` keeps its logins too.
#[tokio::test]
async fn the_required_environment_is_every_variable_that_gives_git_and_gh_their_settings() {
    let state = tempfile::tempdir().unwrap();
    let machine =
        given().with("GIT_CONFIG_COUNT", "1").with("GIT_CONFIG_KEY_0", "user.name").with("GIT_CONFIG_VALUE_0", "Ada");
    let git_environment = git_environment(state.path(), machine);
    let under_the_machines_login = required_environment(&git_environment.current());

    git_environment.apply(GithubCredential::Account(ada()), &Ok(())).await.unwrap();
    let under_an_account = required_environment(&git_environment.current());

    let pushing = [("GIT_CONFIG_KEY_1", "push.autoSetupRemote"), ("GIT_CONFIG_VALUE_1", "true")];
    let machines = [("GIT_CONFIG_COUNT", "2"), ("GIT_CONFIG_KEY_0", "user.name"), ("GIT_CONFIG_VALUE_0", "Ada")];
    assert_eq!(under_the_machines_login, pairs(&[&machines[..], &pushing[..]].concat()));
    let dir = state.path().join("git-credential");
    let (config, gh) = (dir.join("config").display().to_string(), dir.join("gh").display().to_string());
    let include = [("GIT_CONFIG_COUNT", "2"), ("GIT_CONFIG_KEY_0", "include.path"), ("GIT_CONFIG_VALUE_0", &config)];
    assert_eq!(under_an_account, pairs(&[&include[..], &pushing[..], &[("GH_CONFIG_DIR", &gh)]].concat()));
}

/// Part of them would leave git a count with a key missing, which it refuses to run with.
#[cfg(unix)]
#[test]
fn there_are_none_when_one_isnt_text() {
    use std::os::unix::ffi::OsStrExt as _;
    let state = tempfile::tempdir().unwrap();
    let machine = given().with("GH_CONFIG_DIR", std::ffi::OsStr::from_bytes(b"/gh/\xff"));

    let git_environment = git_environment(state.path(), machine);

    assert_eq!(required_environment(&git_environment.current()), []);
}
