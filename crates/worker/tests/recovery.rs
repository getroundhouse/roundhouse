//! Archiving and reconnecting after the checkout moved, with real Git worktrees.

#![cfg(test)]

use process::testing::{git as run, git_environment};
use protocol::client::{ApiError, ErrorCode};
use protocol::worker::{RemoveWorkspace, RepoSource};
use std::path::PathBuf;
use worker::{Deleter, git};

struct Checkout {
    dir: tempfile::TempDir,
    repo: PathBuf,
    path: PathBuf,
}

impl Checkout {
    fn ready() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        let path = dir.path().join("alder");
        std::fs::create_dir(&repo).unwrap();
        run(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "one").unwrap();
        run(&repo, &["add", "."]);
        run(&repo, &["commit", "-qm", "one"]);
        run(&repo, &["worktree", "add", "-b", "alder", "../alder"]);
        Self { dir, repo: repo.canonicalize().unwrap(), path }
    }

    async fn remove(&self, force: bool) -> Result<(), ApiError> {
        let asked = RemoveWorkspace {
            source: RepoSource::Checkout { path: self.repo.display().to_string() },
            path: self.path.display().to_string(),
            force,
            own: None,
        };
        // Leave anything moved aside for the temporary directory to clean up.
        let deleter = Deleter::new("git", ["--version"]);
        git::remove_workspace(&git_environment().given(), &self.repo, &asked, &deleter).await
    }
}

#[tokio::test]
async fn missing_checkout_allows_an_empty_folder_and_a_retry_after_removal() {
    let archived = Checkout::ready();
    std::fs::rename(&archived.repo, archived.dir.path().join("moved")).unwrap();
    std::fs::remove_dir_all(&archived.path).unwrap();
    std::fs::create_dir(&archived.path).unwrap();
    let status =
        git::archive_status(&git_environment().given(), &archived.repo, archived.path.to_str().unwrap()).await.unwrap();
    assert!(status.loss_if_removed().is_none());
    archived.remove(false).await.unwrap();
    assert!(!archived.path.exists());
    archived.remove(false).await.unwrap();
}

#[tokio::test]
async fn missing_checkout_needs_force_to_remove_files_and_preserves_the_moved_branch() {
    let archived = Checkout::ready();
    let moved = archived.dir.path().join("moved");
    std::fs::rename(&archived.repo, &moved).unwrap();
    let warning = git::archive_status(&git_environment().given(), &archived.repo, archived.path.to_str().unwrap())
        .await
        .unwrap_err();
    assert_eq!(warning.code, ErrorCode::NeedsForce);
    assert!(warning.message.contains("committed and uncommitted"));
    let refused = archived.remove(false).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::NeedsForce);
    assert!(archived.path.join("a.txt").exists());
    archived.remove(true).await.unwrap();
    assert!(!archived.path.exists());
    assert!(!run(&moved, &["branch", "--list", "alder"]).is_empty());
}

#[tokio::test]
async fn reconnect_repairs_existing_worktrees_but_rejects_another_checkout() {
    let old = Checkout::ready();
    let moved = old.dir.path().join("moved");
    std::fs::rename(&old.repo, &moved).unwrap();
    std::fs::write(old.path.join("a.txt"), "edited").unwrap();
    let other = Checkout::ready();
    let given = git_environment().given();
    let mut asked = protocol::worker::RepairCheckout {
        path: other.repo.display().to_string(),
        url: None,
        worktrees: vec![old.path.display().to_string()],
    };
    assert_eq!(git::repair_checkout(&given, &asked).await.unwrap_err().code, ErrorCode::Conflict);
    asked.path = moved.display().to_string();
    git::repair_checkout(&given, &asked).await.unwrap();
    git::repair_checkout(&given, &asked).await.unwrap();
    assert_eq!(run(&old.path, &["branch", "--show-current"]), "alder");
    assert_eq!(run(&old.path, &["status", "--short"]), "M a.txt");
}

#[tokio::test]
async fn an_edit_after_the_empty_check_is_protected_even_without_git_metadata() {
    let old = Checkout::ready();
    std::fs::rename(&old.repo, old.dir.path().join("moved")).unwrap();
    std::fs::remove_dir_all(&old.path).unwrap();
    std::fs::create_dir(&old.path).unwrap();
    let given = git_environment().given();
    let checked = git::archive_status(&given, &old.repo, old.path.to_str().unwrap()).await.unwrap();
    assert!(checked.loss_if_removed().is_none());
    let added = old.path.join("last-minute");
    std::fs::write(&added, "kept").unwrap();
    assert_eq!(old.remove(false).await.unwrap_err().code, ErrorCode::NeedsForce);
    assert_eq!(std::fs::read_to_string(added).unwrap(), "kept");
    old.remove(true).await.unwrap();
    assert!(!old.path.exists());
}

#[tokio::test]
async fn even_force_leaves_a_replacement_repository_in_place() {
    let old = Checkout::ready();
    std::fs::rename(&old.repo, old.dir.path().join("moved")).unwrap();
    std::fs::remove_file(old.path.join(".git")).unwrap();
    run(&old.path, &["init", "-q"]);
    assert_eq!(old.remove(true).await.unwrap_err().code, ErrorCode::Worker);
    assert!(old.path.join(".git").is_dir());
}

#[tokio::test]
async fn reconnecting_first_still_allows_an_empty_folder_git_already_forgot() {
    let old = Checkout::ready();
    run(&old.repo, &["worktree", "remove", "../alder"]);
    std::fs::create_dir(&old.path).unwrap();
    let given = git_environment().given();
    let status = git::archive_status(&given, &old.repo, old.path.to_str().unwrap()).await.unwrap();
    assert!(status.loss_if_removed().is_none());
    old.remove(false).await.unwrap();
    assert!(!old.path.exists());
}
