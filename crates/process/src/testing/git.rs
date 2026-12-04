use std::path::Path;
use std::process::Command;

use super::WholeEnvironment;

const NOTHING: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

/// An environment in which none of the person's git settings changes what git does in a test. The code under test's git
/// is given it with [`WholeEnvironment::given`].
pub fn git_environment() -> WholeEnvironment {
    let mut environment = WholeEnvironment::kept();
    environment
        .set("GIT_CONFIG_GLOBAL", NOTHING)
        .set("GIT_CONFIG_NOSYSTEM", "1")
        .set("GIT_AUTHOR_NAME", "t")
        .set("GIT_AUTHOR_EMAIL", "t@example.com")
        .set("GIT_COMMITTER_NAME", "t")
        .set("GIT_COMMITTER_EMAIL", "t@example.com")
        .set("GIT_TERMINAL_PROMPT", "0");
    environment
}

pub fn git_in(dir: &Path) -> Command {
    let mut git = git_environment().command("git");
    git.current_dir(dir);
    git
}

pub fn git(dir: &Path, args: &[&str]) -> String {
    let output = git_in(dir).args(args).output().unwrap_or_else(|e| panic!("couldn't run git {args:?}: {e}"));
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "git {args:?} failed ({}): {said}", output.status);
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_s_git_reads_only_the_repository_s_config() {
        let dir = tempfile::tempdir().unwrap();
        git(dir.path(), &["init", "-q", "-b", "main"]);

        let scopes = git(dir.path(), &["config", "--list", "--show-scope"]);

        assert!(scopes.lines().all(|line| line.starts_with("local\t")), "{scopes}");
    }

    #[test]
    fn a_failure_says_how_git_ended() {
        let dir = tempfile::tempdir().unwrap();
        let ended = git_in(dir.path()).args(["rev-parse", "HEAD"]).output().unwrap().status;

        let failed = std::panic::catch_unwind(|| git(dir.path(), &["rev-parse", "HEAD"])).unwrap_err();

        let said = failed.downcast_ref::<String>().expect("a message");
        assert!(said.starts_with(&format!("git [\"rev-parse\", \"HEAD\"] failed ({ended}): ")), "{said}");
        assert!(said.contains("not a git repository"), "{said}");
    }
}
