//! A base image's worktree, and the workspace that takes it over.

use std::path::Path;

use protocol::client::ErrorCode;
use protocol::model::BranchName;

use super::super::{Place, make_base_image_worktree, prepare_workspace, restore_workspace};
use super::support::{changes, cloned, run};
use crate::testing::given;

#[tokio::test]
async fn a_workspace_takes_over_a_base_image_s_worktree_and_keeps_what_was_built_there() {
    let dir = tempfile::tempdir().unwrap();
    let (origin, clone) = cloned(dir.path());
    let first = run(&origin, &["rev-parse", "HEAD"]);
    let root = dir.path().join("ws");
    let place = Place::of_repository(&root, "repo");

    let built = make_base_image_worktree(&given(), place, &clone).await.unwrap();
    let on_no_branch = run(&built.path, &["branch", "--show-current"]);
    // What a script leaves: what it built, which git ignores, and a change to a file git tracks.
    std::fs::create_dir(built.path.join("ignored")).unwrap();
    std::fs::write(built.path.join("ignored/built"), "warm\n").unwrap();
    std::fs::write(built.path.join("a.txt"), "changed by the script\n").unwrap();
    // The default branch moves on once the image is made.
    std::fs::write(origin.join("b.txt"), "later\n").unwrap();
    run(&origin, &["add", "."]);
    run(&origin, &["commit", "-qm", "later"]);
    let later = run(&origin, &["rev-parse", "HEAD"]);
    let ready = prepare_workspace(&given(), place, &clone, &BranchName::from("alder/start"), None).await.unwrap();
    let again = prepare_workspace(&given(), place, &clone, &BranchName::from("birch/start"), None).await;

    assert_eq!((built.base.as_str(), built.commit.as_str(), on_no_branch.as_str()), ("origin/main", &*first, ""));
    let worktree = Path::new(&ready.path);
    assert_eq!((worktree, ready.base_ref.as_str()), (&*built.path, "origin/main"));
    assert_eq!(run(worktree, &["branch", "--show-current"]), "alder/start");
    assert_eq!(run(worktree, &["rev-parse", "HEAD"]), later, "fetched, so it starts at the newest commit");
    assert_eq!(std::fs::read_to_string(worktree.join("ignored/built")).unwrap(), "warm\n");
    assert_eq!(changes(worktree), "", "what the script changed in a file git tracks is dropped");
    assert_eq!(again.err().map(|e| e.code), Some(ErrorCode::Conflict), "it's a workspace's now, and no image's");
}

#[tokio::test]
async fn a_workspace_put_back_takes_over_a_base_image_s_worktree_on_its_branch() {
    let dir = tempfile::tempdir().unwrap();
    let (_origin, clone) = cloned(dir.path());
    let root = dir.path().join("ws");
    let built = make_base_image_worktree(&given(), Place::of_repository(&root, "repo"), &clone).await.unwrap();
    std::fs::create_dir(built.path.join("ignored")).unwrap();
    std::fs::write(built.path.join("ignored/built"), "warm\n").unwrap();
    std::fs::write(built.path.join("a.txt"), "changed by the script\n").unwrap();
    // The branch an archive's bundle puts back before the worktree is.
    run(&clone, &["branch", "alder/start", "origin/main"]);
    let (path, branch) = (built.path.to_string_lossy().into_owned(), BranchName::from("alder/start"));

    restore_workspace(&given(), &clone, &path, &branch).await.unwrap();
    let again = restore_workspace(&given(), &clone, &path, &branch).await;

    assert_eq!(run(&built.path, &["branch", "--show-current"]), "alder/start");
    assert_eq!(std::fs::read_to_string(built.path.join("ignored/built")).unwrap(), "warm\n");
    assert_eq!(changes(&built.path), "", "what the script changed in a file git tracks is dropped");
    assert_eq!(again.err().map(|e| e.code), Some(ErrorCode::Conflict), "it's a workspace's now, and no image's");
}
