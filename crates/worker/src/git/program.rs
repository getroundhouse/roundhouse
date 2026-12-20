use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use process::Environment;
use tokio::process::Command;
use tokio::sync::OnceCell;

use super::path_from_git;

/// Finding git normally takes milliseconds. A stalled lookup should leave time for the launcher to run it.
const LOOKUP_LIMIT: Duration = Duration::from_secs(1);

struct AppleGit {
    selection: [Option<OsString>; 3],
    path: Option<PathBuf>,
}

static APPLE: OnceCell<AppleGit> = OnceCell::const_new();

/// On a Mac, look up Apple's git while the worker connects to its hub. Only macOS has this launcher.
pub(crate) fn start_lookup(given: Arc<Environment>) {
    if cfg!(target_os = "macos") && !APPLE.initialized() {
        tokio::spawn(async move { find(&given).await });
    }
}

/// On a Mac, `/usr/bin/git` looks up the selected developer tools on every call. Share that lookup across the
/// worker's commands, including those that start together.
pub(super) async fn find(given: &Environment) -> PathBuf {
    let git = given.resolve("git");
    if !cfg!(target_os = "macos") || git != Path::new("/usr/bin/git") {
        return git;
    }
    selected(given, &APPLE).await.unwrap_or(git)
}

async fn selected(given: &Environment, apple: &OnceCell<AppleGit>) -> Option<PathBuf> {
    let selection = ["DEVELOPER_DIR", "SDKROOT", "TOOLCHAINS"].map(|name| given.var(name));
    let found = apple
        .get_or_init(|| async {
            let path = lookup(given).await;
            if path.is_none() {
                tracing::debug!(name: "git.lookup_failed", "Couldn't locate Apple's git, using its launcher");
            }
            AppleGit { selection: selection.clone(), path }
        })
        .await;
    // Leave it to the launcher if the selection differs or an Xcode update took the binary away.
    let path = found.path.as_ref()?;
    (found.selection == selection && path.is_file()).then(|| path.clone())
}

async fn lookup(given: &Environment) -> Option<PathBuf> {
    let mut xcrun = Command::new("/usr/bin/xcrun");
    xcrun.args(["--find", "git"]).stdin(Stdio::null()).kill_on_drop(true);
    given.apply(xcrun.as_std_mut());
    let output = tokio::time::timeout(LOOKUP_LIMIT, xcrun.output()).await.ok()?.ok()?;
    let path = path_from_git(output.stdout.trim_ascii_end());
    (output.status.success() && path.is_absolute()).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::given;

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn the_worker_runs_apples_git_directly_only_when_the_launcher_is_first_on_path() {
        use crate::git::command;

        let dir = tempfile::tempdir().unwrap();
        let apple = given().with("PATH", "/usr/bin:/bin");
        let custom = dir.path().join("git");
        std::os::unix::fs::symlink("/usr/bin/git", &custom).unwrap();
        let path = std::env::join_paths([dir.path(), Path::new("/usr/bin")]).unwrap();

        start_lookup(Arc::new(apple.clone()));
        waiting::task::until(Duration::from_secs(5), "the worker to find git at startup", || APPLE.initialized()).await;
        let git = command(&apple, dir.path(), &[]).await;
        let preferred = command(&apple.with("PATH", path), dir.path(), &[]).await;

        let program = Path::new(git.as_std().get_program());
        assert!(program.is_absolute() && program.is_file(), "{program:?}");
        assert_ne!(program, Path::new("/usr/bin/git"));
        assert_eq!(preferred.as_std().get_program(), custom);
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn a_failed_lookup_leaves_git_to_the_launcher() {
        let dir = tempfile::tempdir().unwrap();
        let missing = given().with("DEVELOPER_DIR", dir.path().join("missing"));
        let apple = OnceCell::new();

        assert_eq!(selected(&missing, &apple).await, None);
        assert!(apple.initialized(), "a failed lookup is kept too");
    }

    #[tokio::test]
    async fn the_worker_reuses_the_path_only_while_the_selection_matches_and_git_is_still_there() {
        let git = tempfile::NamedTempFile::new().unwrap();
        let selection = [None, None, None];
        let apple = OnceCell::new_with(Some(AppleGit { selection, path: Some(git.path().to_owned()) }));
        let other = given().with("DEVELOPER_DIR", "other");

        assert_eq!(selected(&given(), &apple).await.as_deref(), Some(git.path()));
        assert_eq!(selected(&other, &apple).await, None);
        git.close().unwrap();
        assert_eq!(selected(&given(), &apple).await, None);
    }
}
