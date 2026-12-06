use std::path::{Path, PathBuf};

use protocol::client::ErrorCode;
use spec_link::spec;

use super::*;
use crate::testing::given;

fn run(cwd: &Path, args: &[&str]) {
    process::testing::git(cwd, args);
}

fn repo_and_worktree(dir: &Path, gitignore: &str) -> (PathBuf, PathBuf) {
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    run(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join(".gitignore"), gitignore).unwrap();
    std::fs::write(repo.join("tracked.txt"), "tracked\n").unwrap();
    run(&repo, &["add", "."]);
    run(&repo, &["commit", "-qm", "first"]);
    let worktree = dir.join("worktree");
    run(&repo, &["worktree", "add", "-q", "-b", "w", worktree.to_str().unwrap()]);
    (repo, worktree)
}

fn write(path: PathBuf, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn sandbox() -> ProviderKind {
    ProviderKind::new("microsandbox")
}

#[test]
#[spec(
    "workspaces/repository-settings.md",
    "a-repository-s-settings-are-in-roundhouse-settings-toml-committed-with-its-code"
)]
fn a_worktree_s_own_file_sets_its_scripts_and_the_files_to_copy() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path().join(".roundhouse/settings.toml"),
        "file_include_globs = \"a\\nb\\n\"\n[scripts]\nsetup = \"make\"\narchive = \"make clean\"\nbase_image = \"make all\"\n",
    );
    let mut warnings = Vec::new();

    let settings = load_settings(None, dir.path(), None, None, &mut warnings);

    let expected = Settings {
        setup: Some("make".into()),
        archive: Some("make clean".into()),
        base_image: Some("make all".into()),
        file_include_globs: Some("a\nb\n".into()),
    };
    assert_eq!((settings, warnings), (expected, vec![]));
}

const FOR_A_SANDBOX: &str = r#"
file_include_globs = ".env*"

[scripts]
setup = "make"
archive = "make clean"

[provider.microsandbox]
file_include_globs = "sandbox.env"

[provider.microsandbox.scripts]
setup = "apt-get install make && make"

[provider.elsewhere.scripts]
archive = "never run"
"#;

#[test]
#[spec(
    "workspaces/repository-settings.md",
    "a-provider-kind-section-replaces-only-what-it-names-for-workspaces-on-that-kind-of-provider"
)]
fn a_provider_s_section_replaces_what_it_names_and_leaves_the_rest_to_the_top_of_the_file() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path().join(".roundhouse/settings.toml"), FOR_A_SANDBOX);
    let read = |provider: Option<&ProviderKind>| {
        let mut warnings = Vec::new();
        let settings = load_settings(None, dir.path(), None, provider, &mut warnings);
        assert_eq!(warnings, Vec::<String>::new());
        settings
    };
    let top = Settings {
        setup: Some("make".into()),
        archive: Some("make clean".into()),
        base_image: None,
        file_include_globs: Some(".env*".into()),
    };

    let in_a_sandbox = read(Some(&sandbox()));

    assert_eq!(in_a_sandbox.setup.as_deref(), Some("apt-get install make && make"));
    assert_eq!(in_a_sandbox.file_include_globs.as_deref(), Some("sandbox.env"));
    assert_eq!(in_a_sandbox.archive.as_deref(), Some("make clean"), "the section names none, so the file's");
    assert_eq!(read(Some(&ProviderKind::new("local"))), top, "a kind with no section");
    assert_eq!(read(None), top, "a worker that wasn't told its kind");
}

/// A section sits under what its own file says and over every file after, so a person's own script for every provider
/// still wins over the repository's for one.
#[test]
#[spec(
    "workspaces/repository-settings.md",
    "a-person-s-own-settings-are-in-roundhouse-settings-local-toml-in-the-repository-s-checkout-and-win-over-what-s-committed",
    unconfirmed
)]
fn a_person_s_own_file_wins_over_the_committed_one_whichever_part_of_it_speaks() {
    let dir = tempfile::tempdir().unwrap();
    let (repo, worktree) = (dir.path().join("r"), dir.path().join("w"));
    write(worktree.join(".roundhouse/settings.toml"), FOR_A_SANDBOX);
    write(
        repo.join(".roundhouse/settings.local.toml"),
        "[scripts]\nsetup = \"mine\"\n[provider.microsandbox.scripts]\narchive = \"mine, in a sandbox\"\n",
    );
    let mut warnings = Vec::new();

    let settings = load_settings(Some(&repo), &worktree, None, Some(&sandbox()), &mut warnings);

    assert_eq!(settings.setup.as_deref(), Some("mine"), "over the committed file's section for sandboxes");
    assert_eq!(settings.archive.as_deref(), Some("mine, in a sandbox"));
    assert_eq!(settings.file_include_globs.as_deref(), Some("sandbox.env"), "which the person's own file doesn't set");
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
#[spec("workspaces/repository-settings.md", "a-repository-set-up-for-conductor-works-unchanged")]
fn more_specific_settings_win_and_gaps_fall_through() {
    let dir = tempfile::tempdir().unwrap();
    let (repo, worktree, home) = (dir.path().join("r"), dir.path().join("w"), dir.path().join("h"));
    write(repo.join(".conductor/settings.local.toml"), "[scripts]\nsetup = \"local\"\n");
    write(
        worktree.join(".conductor/settings.toml"),
        "file_include_globs = \"a\\nb\\n\"\n[scripts]\nsetup = \"shared\"\narchive = \"shared-archive\"\n",
    );
    write(home.join(".conductor/settings.toml"), "[scripts]\nsetup = \"user\"\narchive = \"user-archive\"\n");
    let mut warnings = Vec::new();
    let settings = load_settings(Some(&repo), &worktree, Some(&home), Some(&sandbox()), &mut warnings);
    assert_eq!(settings.setup.as_deref(), Some("local"));
    assert_eq!(settings.archive.as_deref(), Some("shared-archive"));
    assert_eq!(settings.file_include_globs.as_deref(), Some("a\nb\n"));
    assert!(warnings.is_empty());
}

/// Roundhouse's file comes before Conductor's at the same place, and no further: a person's own file for Conductor
/// still wins over what the repository commits for Roundhouse.
#[test]
#[spec("workspaces/repository-settings.md", "a-repository-set-up-for-conductor-works-unchanged", unconfirmed)]
fn conductor_s_file_is_read_after_roundhouse_s_beside_it_and_has_no_sections_for_providers() {
    let dir = tempfile::tempdir().unwrap();
    let (repo, worktree, home) = (dir.path().join("r"), dir.path().join("w"), dir.path().join("h"));
    write(repo.join(".conductor/settings.local.toml"), "[scripts]\nsetup = \"conductor's, mine\"\n");
    write(
        worktree.join(".roundhouse/settings.toml"),
        "[scripts]\nsetup = \"roundhouse's\"\narchive = \"roundhouse's\"\n",
    );
    write(
        worktree.join(".conductor/settings.toml"),
        "file_include_globs = \"conductor's\"\n[scripts]\narchive = \"conductor's\"\n\
         [provider.microsandbox]\nfile_include_globs = \"never read\"\n",
    );
    write(home.join(".conductor/settings.toml"), "file_include_globs = \"at home\"\n");
    let mut warnings = Vec::new();

    let settings = load_settings(Some(&repo), &worktree, Some(&home), Some(&sandbox()), &mut warnings);

    assert_eq!(settings.setup.as_deref(), Some("conductor's, mine"));
    assert_eq!(settings.archive.as_deref(), Some("roundhouse's"));
    assert_eq!(settings.file_include_globs.as_deref(), Some("conductor's"));
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
#[spec("workspaces/repository-settings.md", "a-settings-file-that-isn-t-valid-toml-is-skipped")]
fn a_broken_settings_file_is_a_warning_rather_than_a_failure() {
    let dir = tempfile::tempdir().unwrap();
    let (repo, worktree) = (dir.path().join("r"), dir.path().join("w"));
    write(repo.join(".roundhouse/settings.local.toml"), "not [ toml");
    write(repo.join(".conductor/settings.local.toml"), "nor = this");
    write(worktree.join(".conductor/settings.toml"), "[scripts]\nsetup = \"shared\"\n");
    let mut warnings = Vec::new();
    let settings = load_settings(Some(&repo), &worktree, None, None, &mut warnings);
    assert_eq!(settings.setup.as_deref(), Some("shared"));
    assert_eq!(warnings.len(), 2, "{warnings:?}");
}

#[tokio::test]
async fn by_default_only_ignored_env_files_are_copied() {
    let dir = tempfile::tempdir().unwrap();
    let (repo, worktree) = repo_and_worktree(dir.path(), ".env*\nsecret.txt\nnode_modules/\n");
    write(repo.join(".env.local"), "A=1\n");
    write(repo.join("secret.txt"), "ignored, but not an env file\n");
    write(repo.join("node_modules/x/.env.sample"), "deep\n");
    write(repo.join(".env-untracked-not-ignored-wont-exist"), "x");
    write(repo.join("work-in-progress.txt"), "not ignored, so it's the user's work\n");

    let mut warnings = Vec::new();
    let mut copied = copy_local_files(&given(), Some(&repo), &worktree, &Settings::default(), &mut warnings).await;
    copied.sort();
    assert!(copied.contains(&".env.local".to_string()), "{copied:?}");
    assert_eq!(std::fs::read_to_string(worktree.join(".env.local")).unwrap(), "A=1\n");
    assert!(!worktree.join("secret.txt").exists());
    assert!(!worktree.join("work-in-progress.txt").exists());
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[tokio::test]
async fn worktreeinclude_decides_what_is_copied() {
    let dir = tempfile::tempdir().unwrap();
    let (repo, worktree) = repo_and_worktree(dir.path(), ".env*\nconfig/*.local.json\n");
    write(repo.join(".worktreeinclude"), "# just this\nconfig/*.local.json\n");
    write(repo.join("config/app.local.json"), "{}\n");
    write(repo.join(".env"), "A=1\n");
    let copied = copy_local_files(&given(), Some(&repo), &worktree, &Settings::default(), &mut Vec::new()).await;
    assert_eq!(copied, vec!["config/app.local.json".to_string()]);
    assert!(!worktree.join(".env").exists(), "an include file replaces the default, it doesn't add to it");
}

#[tokio::test]
async fn the_settings_globs_are_used_when_there_is_no_include_file() {
    let dir = tempfile::tempdir().unwrap();
    let (repo, worktree) = repo_and_worktree(dir.path(), "certs/\n");
    write(repo.join("certs/local.pem"), "pem\n");
    let settings = Settings { file_include_globs: Some("certs/*.pem\n".into()), ..Default::default() };
    let copied = copy_local_files(&given(), Some(&repo), &worktree, &settings, &mut Vec::new()).await;
    assert_eq!(copied, vec!["certs/local.pem".to_string()]);
}

#[tokio::test]
async fn an_existing_file_is_never_overwritten_and_symlinks_are_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let (repo, worktree) = repo_and_worktree(dir.path(), ".env*\n");
    write(repo.join(".env"), "from the checkout\n");
    write(worktree.join(".env"), "already here\n");
    std::os::unix::fs::symlink("/etc/hosts", repo.join(".env.link")).unwrap();
    let copied = copy_local_files(&given(), Some(&repo), &worktree, &Settings::default(), &mut Vec::new()).await;
    assert!(copied.is_empty(), "{copied:?}");
    assert_eq!(std::fs::read_to_string(worktree.join(".env")).unwrap(), "already here\n");
    assert!(!worktree.join(".env.link").exists());
}

#[tokio::test]
async fn scripts_run_in_the_worktree_with_the_environment_and_log_their_output() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("setup.log");
    let env = vec![("CONDUCTOR_WORKSPACE_NAME".to_string(), "alder".to_string())];
    let status = run_script(
        &given(),
        "echo out $CONDUCTOR_WORKSPACE_NAME; pwd; echo err >&2; exit 3",
        dir.path(),
        &env,
        &log,
        |_| {},
    )
    .await
    .unwrap();
    assert_eq!(status.code(), Some(3));
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(text.contains("out alder"), "{text}");
    assert!(text.contains("err"), "{text}");
    assert!(text.contains(dir.path().file_name().unwrap().to_str().unwrap()), "{text}");
}

/// Here because its worktree has gone, as a script on Windows can't run without Git for Windows' `bash` either.
#[tokio::test]
async fn a_script_that_cant_run_says_why_in_its_log() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("setup.log");

    let ran = run_script(&given(), "true", &dir.path().join("gone"), &[], &log, |_| {}).await;

    let error = ran.unwrap_err();
    assert_eq!(error.code, ErrorCode::Worker);
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(text.contains(&error.message), "{text}");
}

#[test]
fn the_log_tail_is_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("setup.log");
    std::fs::write(&log, "x".repeat(1000) + "end").unwrap();
    let tail = read_log_tail(&log, 10);
    assert_eq!(tail.len(), 10);
    assert!(tail.ends_with("end"));
    assert_eq!(read_log_tail(&dir.path().join("missing"), 10), "");
}
