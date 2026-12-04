use crate::testing::given;
use std::path::{Path, PathBuf};

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{BranchName, CommitId};
use protocol::worker::ChildBranch;

use super::add_child_worktree;
use crate::git::tests::{new_repo, post_checkout_hook, prepare, run};

struct Made {
    _dir: tempfile::TempDir,
    root: PathBuf,
    repo: PathBuf,
    alder: PathBuf,
}

async fn workspace() -> Made {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    let root = dir.path().join("ws");
    let alder = PathBuf::from(prepare(&root, &repo, "alder", None).await.unwrap().path);
    std::fs::write(alder.join("b.txt"), "the workspace's\n").unwrap();
    run(&alder, &["add", "."]);
    run(&alder, &["commit", "-qm", "the workspace's work"]);
    Made { _dir: dir, root, repo, alder }
}

fn children(root: &Path) -> PathBuf {
    root.join("repo").join(".children")
}

#[derive(Debug)]
struct Added {
    path: PathBuf,
    commit: CommitId,
    warnings: Vec<String>,
}

async fn add(made: &Made, directory: &str, on: ChildBranch) -> Result<Added, ApiError> {
    let path = children(&made.root).join(directory);
    let mut warnings = Vec::new();
    let commit = add_child_worktree(&given(), &made.alder, &path, &on, &mut warnings).await?;
    Ok(Added { path, commit, warnings })
}

fn new(branch: &str, base: &str) -> ChildBranch {
    ChildBranch::New { branch: BranchName::from(branch), base: base.to_string() }
}

fn existing(branch: &str) -> ChildBranch {
    ChildBranch::Existing { branch: BranchName::from(branch) }
}

fn code<T>(result: Result<T, ApiError>) -> Option<ErrorCode> {
    result.err().map(|e| e.code)
}

#[tokio::test]
async fn a_new_branch_starts_from_what_the_workspace_has_checked_out() {
    let made = workspace().await;

    let added = add(&made, "alder/try", new("alder/try", "HEAD")).await.unwrap();

    assert_eq!(added.commit.as_str(), run(&made.alder, &["rev-parse", "HEAD"]));
    assert_eq!(run(&added.path, &["branch", "--show-current"]), "alder/try");
    assert!(added.path.join("b.txt").exists(), "the workspace's commit is there");
}

#[tokio::test]
async fn a_branch_that_exists_is_checked_out_as_it_is() {
    let made = workspace().await;
    run(&made.repo, &["branch", "alder/old", "main"]);

    let added = add(&made, "alder/old", existing("alder/old")).await.unwrap();

    assert_eq!(added.commit.as_str(), run(&made.repo, &["rev-parse", "main"]));
    assert_eq!(run(&added.path, &["branch", "--show-current"]), "alder/old");
}

#[tokio::test]
async fn what_git_cant_make_there_is_refused_and_nothing_is_left_behind() {
    let made = workspace().await;
    let beside = made.alder.with_file_name("beech");
    let outside =
        add_child_worktree(&given(), &made.alder, &beside, &new("alder/fresh", "HEAD"), &mut Vec::new()).await;

    let refused = [
        (code(outside), ErrorCode::InvalidRequest),
        (code(add(&made, "../out", new("alder/fresh", "HEAD")).await), ErrorCode::InvalidRequest),
        (code(add(&made, "alder/.deleting", new("alder/fresh", "HEAD")).await), ErrorCode::InvalidRequest),
        (code(add(&made, "alder/x/y", new("alder/fresh", "HEAD")).await), ErrorCode::InvalidRequest),
        (code(add(&made, "alder", new("alder/fresh", "HEAD")).await), ErrorCode::InvalidRequest),
        (code(add(&made, "beech/fresh", new("alder/fresh", "HEAD")).await), ErrorCode::InvalidRequest),
        (code(add(&made, "alder/fresh", new("alder/fresh", "no-such-base")).await), ErrorCode::InvalidRequest),
    ];

    for (at, (got, wanted)) in refused.iter().enumerate() {
        assert_eq!(*got, Some(*wanted), "refusal {at}");
    }
    let left = std::fs::read_dir(children(&made.root).join("alder")).map_or(0, Iterator::count);
    assert_eq!(left, 0, "no worktree was made");
    assert!(!beside.exists(), "nor one beside the workspace's worktree");
    assert!(run(&made.repo, &["branch", "--list", "alder/fresh"]).is_empty(), "nor a branch");
    let added = add(&made, "alder/fresh", new("alder/fresh", "HEAD")).await.unwrap();
    let again = add(&made, "alder/fresh", new("alder/other", "HEAD")).await;
    assert!(added.path.exists());
    assert_eq!(code(again), Some(ErrorCode::NameTaken), "its directory is taken");
}

#[tokio::test]
async fn one_asked_for_again_is_what_was_made_before() {
    let made = workspace().await;
    let first = add(&made, "alder/x", new("alder/x", "HEAD")).await.unwrap();
    std::fs::write(first.path.join("kept.txt"), "work since\n").unwrap();

    let again = add(&made, "alder/x", new("alder/x", "HEAD")).await.unwrap();
    let later = add(&made, "alder/x", existing("alder/x")).await.unwrap();

    assert_eq!((&again.commit, &later.commit), (&first.commit, &first.commit));
    assert!(again.warnings.is_empty() && later.warnings.is_empty(), "each found it made, rather than failing");
    assert!(first.path.join("kept.txt").exists(), "and left as it was");
}

#[tokio::test]
async fn one_git_was_stopped_part_way_through_making_is_made_again() {
    let made = workspace().await;
    let first = add(&made, "alder/x", new("alder/x", "HEAD")).await.unwrap();
    std::fs::remove_file(first.path.join("b.txt")).unwrap();
    run(&made.repo, &["worktree", "lock", "--reason", "initializing", first.path.to_str().unwrap()]);

    let again = add(&made, "alder/x", new("alder/x", "HEAD")).await.unwrap();

    assert!(again.path.join("b.txt").exists(), "its files are there");
    assert_eq!(run(&again.path, &["branch", "--show-current"]), "alder/x");
    let listed = run(&made.repo, &["worktree", "list", "--porcelain"]);
    assert!(!listed.contains("locked"), "git's lock went with what it left: {listed}");
}

/// A new branch that's taken is refused, rather than checked out there.
#[tokio::test]
async fn one_stopped_part_way_on_another_branch_is_made_only_as_asked() {
    let made = workspace().await;
    let first = add(&made, "alder/x", new("alder/other", "HEAD")).await.unwrap();
    run(&made.repo, &["worktree", "lock", "--reason", "initializing", first.path.to_str().unwrap()]);
    run(&made.repo, &["branch", "alder/x"]);

    let again = add(&made, "alder/x", new("alder/x", "HEAD")).await;

    assert_eq!(code(again), Some(ErrorCode::NameTaken));
    assert!(!first.path.exists(), "the one git was stopped part way through is removed");
}

#[tokio::test]
async fn another_repository_s_part_made_worktree_at_the_path_is_left_as_it_is() {
    let made = workspace().await;
    let elsewhere = new_repo(&made.root.join("elsewhere"));
    let path = children(&made.root).join("alder").join("x");
    run(&elsewhere, &["worktree", "add", "-q", "-b", "alder/x", path.to_str().unwrap()]);
    run(&elsewhere, &["worktree", "lock", "--reason", "initializing", path.to_str().unwrap()]);

    let refused = add(&made, "alder/x", new("alder/x", "HEAD")).await;

    assert!(refused.is_err());
    assert!(path.join("a.txt").exists(), "its files are as they were");
}

#[tokio::test]
async fn a_worktree_deleted_without_git_is_made_again() {
    let made = workspace().await;
    let gone = add(&made, "alder/gone", new("alder/gone", "HEAD")).await.unwrap();
    std::fs::remove_dir_all(&gone.path).unwrap();

    let again = add(&made, "alder/gone", existing("alder/gone")).await.unwrap();

    assert!(again.path.join("b.txt").exists(), "made again, on its branch");
}

#[tokio::test]
async fn one_that_would_be_inside_another_worktree_isnt_made() {
    let made = workspace().await;
    let folder = children(&made.root).join("alder");
    run(&made.alder, &["worktree", "add", "-q", "-b", "by-hand", folder.to_str().unwrap()]);

    let inside = add(&made, "alder/y", new("alder/y", "HEAD")).await;

    assert_eq!(code(inside), Some(ErrorCode::NameTaken));
    assert!(!folder.join("y").exists() && folder.exists());
}

#[tokio::test]
async fn another_repository_s_checkout_at_the_path_isnt_what_was_asked_for() {
    let made = workspace().await;
    let other = children(&made.root).join("alder").join("other");
    run(&made.root, &["init", "-q", "-b", "alder/other", other.to_str().unwrap()]);

    let elsewhere = add(&made, "alder/other", new("alder/other", "HEAD")).await;

    assert_eq!(code(elsewhere), Some(ErrorCode::NameTaken));
}

#[tokio::test]
async fn one_left_part_made_without_its_branch_is_made_afresh() {
    let made = workspace().await;
    post_checkout_hook(&made.repo, "git worktree lock --reason initializing \"$PWD\" && exit 1");

    let failed = add(&made, "alder/x", new("alder/x", "HEAD")).await;
    assert_eq!(code(failed), Some(ErrorCode::Worker));
    assert!(run(&made.repo, &["branch", "--list", "alder/x"]).is_empty());

    post_checkout_hook(&made.repo, "exit 0");
    let retried = add(&made, "alder/x", new("alder/x", "HEAD")).await.unwrap();

    assert_eq!(run(&retried.path, &["branch", "--show-current"]), "alder/x");
}
