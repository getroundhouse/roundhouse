//! Reading a file as a commit holds it.

use std::path::Path;

use protocol::client::ErrorCode;
use protocol::model::{CommitId, FileContents};

use super::super::{MAX_TEXT_BYTES, read_at};
use super::support::{PNG, image, text};
use crate::git::tests::{new_repo, run};
use crate::testing::given;

/// It does so after the worktree has changed it, as the side a diff was taken from.
#[tokio::test]
async fn a_file_reads_as_a_commit_held_it() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    let before = [PNG, b"before"].concat();
    std::fs::write(repo.join("shot.png"), &before).unwrap();
    std::fs::write(repo.join(":notes.txt"), "notes\n").unwrap();
    std::fs::create_dir_all(repo.join("src/app")).unwrap();
    std::fs::write(repo.join("src/app/view.rs"), "fn view() {}\n").unwrap();
    let commit = commit_all(&repo);
    std::fs::write(repo.join("shot.png"), [PNG, b"after"].concat()).unwrap();
    std::fs::remove_file(repo.join("a.txt")).unwrap();
    std::fs::remove_dir_all(repo.join("src")).unwrap();

    assert_eq!(read_at(&given(), &repo, &commit, "shot.png").await.unwrap(), image(before));
    assert_eq!(read_at(&given(), &repo, &commit, "a.txt").await.unwrap(), text("one\n"));
    assert_eq!(
        read_at(&given(), &repo, &commit, "src/app/view.rs").await.unwrap(),
        text("fn view() {}\n"),
        "in a folder"
    );
    let notes = read_at(&given(), &repo, &commit, ":notes.txt").await.unwrap();
    assert_eq!(notes, text("notes\n"), "a name, not what git reads into it");
}

/// What the link leads to, outside the worktree, is never read.
#[cfg(unix)]
#[tokio::test]
async fn a_link_at_a_commit_reads_as_the_path_it_leads_to() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    std::fs::write(dir.path().join("outside.txt"), "secret").unwrap();
    std::os::unix::fs::symlink("../outside.txt", repo.join("out")).unwrap();
    std::os::unix::fs::symlink("a.txt", repo.join("notes.txt")).unwrap();
    let commit = commit_all(&repo);

    assert_eq!(read_at(&given(), &repo, &commit, "out").await.unwrap(), text("../outside.txt"));
    assert_eq!(
        read_at(&given(), &repo, &commit, "notes.txt").await.unwrap(),
        text("a.txt"),
        "and one inside the worktree too"
    );
}

#[tokio::test]
async fn a_file_at_a_commit_past_text_s_limit_is_sent_only_if_it_s_an_image() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    let over = usize::try_from(MAX_TEXT_BYTES).unwrap() + 1;
    let mut shot = PNG.to_vec();
    shot.resize(over, 7);
    std::fs::write(repo.join("shot"), &shot).unwrap();
    std::fs::write(repo.join("big.log"), "a".repeat(over)).unwrap();
    let commit = commit_all(&repo);

    assert_eq!(read_at(&given(), &repo, &commit, "shot").await.unwrap(), image(shot));
    assert_eq!(
        read_at(&given(), &repo, &commit, "big.log").await.unwrap(),
        FileContents::TooBig { bytes: MAX_TEXT_BYTES + 1 }
    );
}

/// `git::blob` tests it in full.
#[tokio::test]
async fn a_file_git_lfs_keeps_reads_as_the_file_at_a_commit() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    run(&repo, &["lfs", "install", "--local"]);
    std::fs::write(repo.join(".gitattributes"), "*.png filter=lfs diff=lfs merge=lfs -text\n").unwrap();
    let before = [PNG, b"before"].concat();
    std::fs::write(repo.join("shot.png"), &before).unwrap();
    let commit = commit_all(&repo);
    std::fs::write(repo.join("shot.png"), [PNG, b"after"].concat()).unwrap();

    assert_eq!(read_at(&given(), &repo, &commit, "shot.png").await.unwrap(), image(before));
}

#[tokio::test]
async fn a_commit_without_the_file_or_not_named_in_full_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    std::fs::create_dir_all(repo.join("src")).unwrap();
    std::fs::write(repo.join("src/lib.rs"), "\n").unwrap();
    let commit = commit_all(&repo);
    let refused = async |commit: &CommitId, path| read_at(&given(), &repo, commit, path).await.unwrap_err().code;

    assert_eq!(refused(&commit, "new.txt").await, ErrorCode::NotFound);
    assert_eq!(refused(&CommitId::from("a1".repeat(20)), "a.txt").await, ErrorCode::NotFound, "not a commit here");
    assert_eq!(refused(&commit, "src").await, ErrorCode::InvalidRequest, "a folder");
    assert_eq!(refused(&commit, "src/../a.txt").await, ErrorCode::InvalidRequest);
    for named in ["HEAD", "main", &commit.as_str()[..7]] {
        assert_eq!(refused(&CommitId::from(named), "a.txt").await, ErrorCode::InvalidRequest, "{named}");
    }
}

fn commit_all(repo: &Path) -> CommitId {
    run(repo, &["add", "."]);
    run(repo, &["commit", "-qm", "files"]);
    CommitId::from(run(repo, &["rev-parse", "HEAD"]))
}
