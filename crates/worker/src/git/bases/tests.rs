use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use protocol::client::ErrorCode;
use protocol::comparison::{LocalBase, UpdateBase};
use protocol::model::CommitId;

use super::update::advance;
use super::{choices, update};
use crate::git::tests::{new_repo, run};
use crate::git::worktrees::tests::while_one_is_made;
use crate::testing::given;

fn behind(dir: &Path) -> PathBuf {
    let repo = new_repo(dir);
    run(&repo, &["checkout", "-qb", "feature"]);
    run(&repo, &["commit", "--allow-empty", "-qm", "second"]);
    run(&repo, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    repo
}

fn request(local: &LocalBase) -> UpdateBase {
    UpdateBase { branch: local.branch.clone(), head: local.head.clone(), upstream: local.upstream.clone() }
}

async fn local(repo: &Path) -> LocalBase {
    choices(&given(), repo, "").await.unwrap().local.unwrap()
}

#[tokio::test]
async fn the_default_follows_origin_then_the_main_checkout_even_from_a_linked_worktree() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    let linked = dir.path().join("linked");
    run(&repo, &["branch", "-m", "trunk"]);
    run(&repo, &["worktree", "add", "-q", "-b", "feature", linked.to_str().unwrap()]);
    let read = async || choices(&given(), &linked, "").await.unwrap();

    let checkout = read().await;
    run(&repo, &["update-ref", "refs/remotes/origin/master", "HEAD"]);
    let master = read().await;
    run(&repo, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    let main = read().await;
    run(&repo, &["update-ref", "refs/remotes/origin/trunk", "HEAD"]);
    run(&repo, &["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/trunk"]);
    let trunk = read().await;

    assert_eq!(checkout.default.as_deref(), Some("trunk"));
    assert_eq!(checkout.local, None);
    assert_eq!(master.default.as_deref(), Some("origin/master"));
    assert_eq!(main.default.as_deref(), Some("origin/main"));
    assert_eq!(main.local, None);
    assert_eq!(trunk.default.as_deref(), Some("origin/trunk"));
    assert_eq!(trunk.remotes, ["origin/main", "origin/master", "origin/trunk"]);
    let branch = trunk.local.unwrap();
    assert_eq!(branch.branch, "trunk");
    assert!(branch.in_use);
    assert_eq!((branch.ahead, branch.behind), (0, 0));
}

#[tokio::test]
async fn search_matches_literal_names_and_only_offers_a_commit_for_its_own_hex_prefix() {
    let dir = tempfile::tempdir().unwrap();
    let repo = behind(dir.path());
    let tip = run(&repo, &["rev-parse", "HEAD"]);
    let blob = run(&repo, &["rev-parse", "HEAD:a.txt"]);
    let prefix = &tip[..12];
    run(&repo, &["branch", prefix, "main"]);
    run(&repo, &["update-ref", "refs/remotes/fork/Feature", "main"]);
    run(&repo, &["tag", "-m", "release", "release/feature"]);
    let read = async |query: &str| choices(&given(), &repo, query).await.unwrap();

    let found = read("  ATU ").await;

    assert_eq!(found.branches, ["feature"]);
    assert_eq!(found.remotes, ["fork/Feature"]);
    assert_eq!(found.tags, ["release/feature"]);
    assert_eq!(found.default.as_deref(), Some("origin/main"));
    assert_eq!(found.local.unwrap().branch, "main");
    assert_eq!(read(&prefix.to_uppercase()).await.commit, Some(CommitId::from(tip.as_str())));
    assert_eq!(read(&tip).await.commit, Some(CommitId::from(tip.as_str())));
    assert!(read(&tip[..3]).await.commit.is_none());
    for query in [&blob, "HEAD", "--all", "main^{commit}", "*", "feature\0"] {
        let choices = read(query).await;
        assert!(choices.commit.is_none() && choices.branches.is_empty(), "{query:?}");
    }
}

#[tokio::test]
async fn search_limits_each_group_after_matching() {
    let dir = tempfile::tempdir().unwrap();
    let repo = behind(dir.path());
    let mut write =
        process::testing::git_in(&repo).args(["update-ref", "--stdin"]).stdin(Stdio::piped()).spawn().unwrap();
    let mut input = write.stdin.take().unwrap();
    for n in 0..=100 {
        writeln!(input, "create refs/tags/release-{n:03} HEAD").unwrap();
    }
    drop(input);
    assert!(write.wait().unwrap().success());

    let all = choices(&given(), &repo, "").await.unwrap();
    let last = choices(&given(), &repo, "release-1").await.unwrap();

    assert_eq!(all.tags.len(), 100);
    assert_eq!(all.branches, ["feature", "main"]);
    assert_eq!(all.remotes, ["origin/main"]);
    assert_eq!(last.tags, ["release-100"]);
}

#[tokio::test]
async fn update_in_a_bare_clone_uses_the_last_fetch_and_leaves_the_workspace_alone() {
    let dir = tempfile::tempdir().unwrap();
    let origin = new_repo(dir.path());
    let bare = dir.path().join("bare");
    run(dir.path(), &["init", "--bare", "-q", "-b", "main", "bare"]);
    run(&bare, &["remote", "add", "origin", origin.to_str().unwrap()]);
    run(&origin, &["commit", "--allow-empty", "-qm", "fetched"]);
    let fetched = run(&origin, &["rev-parse", "HEAD"]);
    run(&bare, &["fetch", "-q", "origin"]);
    run(&bare, &["update-ref", "refs/heads/main", "origin/main^"]);
    run(&origin, &["commit", "--allow-empty", "-qm", "unfetched"]);
    let repo = dir.path().join("workspace");
    run(&bare, &["worktree", "add", "-q", "-b", "feature", repo.to_str().unwrap(), "main"]);
    run(&repo, &["commit", "--allow-empty", "-qm", "work"]);
    let tip = run(&repo, &["rev-parse", "HEAD"]);
    let work = repo.join("a.txt");
    std::fs::write(&work, "unsaved\n").unwrap();
    let before = local(&repo).await;
    let asked = request(&before);

    while_one_is_made(&repo, update(&given(), &repo, &asked)).await.unwrap();

    assert_eq!((before.ahead, before.behind, before.in_use), (0, 1, false));
    assert_eq!(run(&repo, &["rev-parse", "main"]), fetched);
    assert_eq!(run(&repo, &["rev-parse", "origin/main"]), fetched);
    assert_eq!(run(&repo, &["rev-parse", "HEAD"]), tip);
    assert_eq!(std::fs::read_to_string(work).unwrap(), "unsaved\n");
    assert_eq!(update(&given(), &repo, &asked).await.unwrap_err().code, ErrorCode::Conflict);
}

#[tokio::test]
async fn update_rechecks_every_checkout_and_refuses_even_a_fresh_request_after_divergence() {
    let dir = tempfile::tempdir().unwrap();
    let repo = behind(dir.path());
    let linked = dir.path().join("linked");
    let asked = request(&local(&repo).await);
    run(&repo, &["worktree", "add", "-q", linked.to_str().unwrap(), "main"]);

    for cwd in [&repo, &linked] {
        assert!(local(cwd).await.in_use);
        assert_eq!(update(&given(), cwd, &asked).await.unwrap_err().code, ErrorCode::Conflict);
    }
    assert_eq!(run(&linked, &["rev-parse", "HEAD"]), asked.head.as_str());
    run(&linked, &["commit", "--allow-empty", "-qm", "other"]);
    run(&linked, &["checkout", "-q", "--detach"]);
    let fork = local(&repo).await;

    assert_eq!((fork.ahead, fork.behind, fork.in_use), (1, 1, false));
    assert_eq!(update(&given(), &repo, &request(&fork)).await.unwrap_err().code, ErrorCode::Conflict);
    assert_eq!(run(&repo, &["rev-parse", "main"]), fork.head.as_str());
}

#[tokio::test]
async fn the_request_cannot_choose_another_branch_or_supply_revision_expressions_or_commands() {
    let dir = tempfile::tempdir().unwrap();
    let repo = behind(dir.path());
    run(&repo, &["branch", "other", "main"]);
    run(&repo, &["update-ref", "refs/remotes/origin/other", "HEAD"]);
    let asked = request(&local(&repo).await);

    for invalid in [
        UpdateBase { branch: "other".into(), ..asked.clone() },
        UpdateBase { branch: "main\0delete refs/heads/other\0".into(), ..asked.clone() },
        UpdateBase { head: "HEAD^".into(), ..asked.clone() },
        UpdateBase { upstream: "--help".into(), ..asked.clone() },
    ] {
        assert_eq!(update(&given(), &repo, &invalid).await.unwrap_err().code, ErrorCode::Conflict);
    }
    run(&repo, &["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/other"]);
    assert_eq!(update(&given(), &repo, &asked).await.unwrap_err().code, ErrorCode::Conflict);
    for name in ["main", "other"] {
        assert_eq!(run(&repo, &["rev-parse", name]), asked.head.as_str());
    }
}

#[tokio::test]
async fn git_refuses_the_transaction_if_either_tip_moved_after_the_recheck() {
    let dir = tempfile::tempdir().unwrap();
    let repo = behind(dir.path());
    let read = local(&repo).await;
    run(&repo, &["commit", "--allow-empty", "-qm", "newer"]);
    let newer = run(&repo, &["rev-parse", "HEAD"]);

    run(&repo, &["update-ref", "refs/remotes/origin/main", &newer]);
    assert_eq!(advance(&given(), &repo, &read).await.unwrap_err().code, ErrorCode::Worker);
    assert_eq!(run(&repo, &["rev-parse", "main"]), read.head.as_str());
    assert_eq!(run(&repo, &["rev-parse", "origin/main"]), newer);

    run(&repo, &["update-ref", "refs/remotes/origin/main", read.upstream.as_str()]);
    run(&repo, &["update-ref", "refs/heads/main", &newer]);
    assert_eq!(advance(&given(), &repo, &read).await.unwrap_err().code, ErrorCode::Worker);
    assert_eq!(run(&repo, &["rev-parse", "main"]), newer);
}
