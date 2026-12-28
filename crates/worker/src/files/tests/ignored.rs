//! Whether git ignores a file a read gives.

use std::path::Path;

use protocol::model::{FileContents, FileVersion, WorktreeFile};

use super::super::{ignored, worktree_file};
use crate::git::files::entries;
#[cfg(unix)]
use crate::git::ignored::SAID_WITHIN;
use crate::git::tests::{new_repo, run};
use crate::testing::given;

fn one_line(ignored: bool) -> WorktreeFile {
    let contents = FileContents::Text { text: "one\n".into(), version: Some(FileVersion::of(b"one\n")) };
    WorktreeFile { contents, ignored }
}

/// As the list of the worktree's files has `file`: among what git ignores, or in a folder it ignores whole.
async fn listed_as_ignored(repo: &Path, file: &str) -> bool {
    let listed = entries(&given(), repo).await.unwrap().ignored;
    listed.iter().any(|entry| entry == file || (entry.ends_with('/') && file.starts_with(entry.as_str())))
}

#[tokio::test]
async fn a_file_is_ignored_where_the_list_of_the_worktree_s_files_has_it_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    std::fs::write(repo.join(".git/info/exclude"), "*.log\n").unwrap();
    for folder in ["ignored/deep", "src", "logs"] {
        std::fs::create_dir_all(repo.join(folder)).unwrap();
    }
    let files = ["ignored/deep/notes.md", "src/debug.log", "logs/run.log", "kept.log", "src/lib.rs", "new.txt"];
    for file in files {
        std::fs::write(repo.join(file), "one\n").unwrap();
    }
    run(&repo, &["add", "--force", "kept.log", "src/lib.rs"]);
    run(&repo, &["commit", "-qm", "a log git tracks"]);

    for (file, is) in [
        ("ignored/deep/notes.md", true),
        ("src/debug.log", true),
        ("logs/run.log", true),
        ("kept.log", false),
        ("src/lib.rs", false),
        ("new.txt", false),
        ("a.txt", false),
    ] {
        assert_eq!(worktree_file(&given(), &repo, file).await.unwrap(), one_line(is), "{file}");
        assert_eq!(listed_as_ignored(&repo, file).await, is, "{file}, as it's listed");
    }
}

/// Git refuses to say of a path past a link.
#[cfg(unix)]
#[tokio::test]
async fn a_file_reached_through_a_link_is_ignored_where_the_link_is() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    std::fs::create_dir_all(repo.join("docs/deep")).unwrap();
    std::fs::write(repo.join("docs/deep/a.md"), "a\n").unwrap();
    std::fs::write(repo.join(".git/info/exclude"), "venv\n").unwrap();
    std::os::unix::fs::symlink("docs", repo.join("venv")).unwrap();
    std::os::unix::fs::symlink("docs", repo.join("documents")).unwrap();

    assert!(ignored(&given(), &repo, "venv/deep/a.md").await);
    assert!(!ignored(&given(), &repo, "documents/deep/a.md").await);
    assert!(!ignored(&given(), &repo, "docs/deep/a.md").await);
}

#[tokio::test]
async fn a_file_git_says_nothing_of_isn_t_ignored() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("notes.md"), "one\n").unwrap();

    assert_eq!(worktree_file(&given(), dir.path(), "notes.md").await.unwrap(), one_line(false));
    assert!(!ignored(&given(), dir.path(), "../notes.md").await, "not a path in the worktree");
}

#[cfg(unix)]
#[tokio::test(start_paused = true)]
async fn a_git_that_doesn_t_answer_isn_t_waited_for() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    std::fs::create_dir_all(repo.join("ignored")).unwrap();
    std::fs::write(repo.join("ignored/notes.md"), "one\n").unwrap();
    let bin = dir.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    process::testing::write_program(&bin.join("git"), "#!/bin/sh\nexec /bin/sleep 30\n").unwrap();

    let given = given().with("PATH", &bin);
    let asked = tokio::time::Instant::now();

    let said = tokio::time::timeout(SAID_WITHIN * 2, ignored(&given, &repo, "ignored/notes.md")).await;

    assert!(!said.expect("waited for git"));
    assert!(asked.elapsed() >= SAID_WITHIN, "git never started, so nothing was waited for");
}

/// Git reads a name that starts with a colon as something other than a path.
#[cfg(unix)]
#[tokio::test]
async fn a_folder_named_with_a_colon_isn_t_taken_for_the_ignored_one_named_without() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    std::fs::write(repo.join(".git/info/exclude"), "ignored/\n").unwrap();
    for folder in ["ignored", ":ignored"] {
        std::fs::create_dir_all(repo.join(folder)).unwrap();
        std::fs::write(repo.join(folder).join("notes.md"), "one\n").unwrap();
    }

    assert!(ignored(&given(), &repo, "ignored/notes.md").await);
    assert!(!ignored(&given(), &repo, ":ignored/notes.md").await);
}
