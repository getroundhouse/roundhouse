use crate::testing::given;

use protocol::client::ErrorCode;

use super::super::{MAX_FILES, bounded, list, list_up_to, read_folder, read_folder_up_to};
use crate::git::tests::{new_repo, run};

#[spec_link::spec("files/all-files.md", "all-files-lists-every-file-in-the-worktree-ignored-ones-too")]
#[tokio::test]
async fn every_file_is_listed_in_order_ignored_ones_too() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    std::fs::create_dir_all(repo.join("src/app")).unwrap();
    std::fs::write(repo.join("src/app/view.rs"), "fn view() {}\n").unwrap();
    std::fs::write(repo.join("src/lib.rs"), "mod app;\n").unwrap();
    run(&repo, &["add", "."]);
    run(&repo, &["commit", "-qm", "src"]);
    std::fs::write(repo.join("new.txt"), "new\n").unwrap();
    std::fs::write(repo.join(".git/info/exclude"), "*.log\n").unwrap();
    std::fs::write(repo.join("src/debug.log"), "log\n").unwrap();
    std::fs::remove_file(repo.join("src/lib.rs")).unwrap();

    let files = list(&given(), &repo).await.unwrap();

    assert_eq!(
        files.paths,
        [".gitignore", "a.txt", "new.txt", "src/app/view.rs", "src/debug.log"],
        "not the deleted one"
    );
    assert!(files.folders.is_empty(), "{:?}", files.folders);
    assert!(!files.truncated);
}

#[spec_link::spec(
    "files/all-files.md",
    "a-folder-git-ignores-whole-such-as-target-or-node-modules-is-read-only-when-it-s-opened",
    unconfirmed
)]
#[tokio::test]
async fn a_folder_git_ignores_whole_or_another_repository_is_listed_as_a_folder() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    std::fs::create_dir_all(repo.join("ignored/deep")).unwrap();
    std::fs::write(repo.join("ignored/deep/build.log"), "log\n").unwrap();
    let inner = repo.join("vendor/inner");
    std::fs::create_dir_all(&inner).unwrap();
    run(&inner, &["init", "-q"]);
    std::fs::write(inner.join("x.txt"), "x\n").unwrap();

    let files = list(&given(), &repo).await.unwrap();

    assert_eq!(files.paths, [".gitignore", "a.txt"]);
    assert_eq!(files.folders, ["ignored", "vendor/inner"]);
}

#[tokio::test]
async fn a_folder_ignored_by_a_pattern_for_files_is_listed_once_as_a_folder() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    std::fs::write(repo.join(".git/info/exclude"), "*.log\n").unwrap();
    std::fs::create_dir_all(repo.join("logs")).unwrap();
    std::fs::create_dir_all(repo.join("deep/er")).unwrap();
    for log in ["logs/x.log", "logs/y.log", "deep/er/q.log"] {
        std::fs::write(repo.join(log), "log\n").unwrap();
    }

    let files = list(&given(), &repo).await.unwrap();

    // Git lists each of these folders, and then every file in it too.
    assert_eq!(files.paths, [".gitignore", "a.txt"]);
    assert_eq!(files.folders, ["deep", "logs"]);
}

#[tokio::test]
async fn a_submodule_and_a_link_to_a_folder_git_tracks_are_listed_as_folders() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    let sub = dir.path().join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    run(&sub, &["init", "-q"]);
    std::fs::write(sub.join("s.txt"), "s\n").unwrap();
    run(&sub, &["add", "."]);
    run(&sub, &["commit", "-qm", "sub"]);
    run(&repo, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", sub.to_str().unwrap(), "vendor/sub"]);
    std::fs::create_dir_all(repo.join("docs")).unwrap();
    std::fs::write(repo.join("docs/a.md"), "a\n").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("docs", repo.join("documents")).unwrap();
    run(&repo, &["add", "."]);
    run(&repo, &["commit", "-qm", "sub and link"]);

    let files = list(&given(), &repo).await.unwrap();

    assert_eq!(files.paths, [".gitignore", ".gitmodules", "a.txt", "docs/a.md"]);
    let folders: &[&str] = if cfg!(unix) { &["documents", "vendor/sub"] } else { &["vendor/sub"] };
    assert_eq!(files.folders, folders);
}

#[cfg(unix)]
#[tokio::test]
async fn a_new_or_ignored_link_to_a_folder_is_listed_as_a_folder() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    std::fs::create_dir_all(repo.join("docs")).unwrap();
    std::fs::write(repo.join("docs/a.md"), "a\n").unwrap();
    run(&repo, &["add", "."]);
    run(&repo, &["commit", "-qm", "docs"]);
    std::fs::write(repo.join(".git/info/exclude"), "venv\n").unwrap();
    std::os::unix::fs::symlink("docs", repo.join("documents")).unwrap();
    std::os::unix::fs::symlink("docs", repo.join("venv")).unwrap();
    std::os::unix::fs::symlink("a.txt", repo.join("notes.txt")).unwrap();

    let files = list(&given(), &repo).await.unwrap();

    assert_eq!(files.paths, [".gitignore", "a.txt", "docs/a.md", "notes.txt"], "a link to a file is still a file");
    assert_eq!(files.folders, ["documents", "venv"]);
}

#[spec_link::spec(
    "files/all-files.md",
    "a-worktree-with-too-many-files-to-list-shows-only-some-of-them-with-a-note-above-the-list-that-says-so"
)]
#[test]
fn past_the_limit_ignored_files_are_left_out_first_and_then_new_ones() {
    let paths = |names: &[&str]| names.iter().map(ToString::to_string).collect::<Vec<_>>();

    let roomy = bounded([paths(&["b", "a"]), paths(&[]), paths(&["c"])], 3);
    let full = bounded([paths(&["b", "a"]), paths(&[]), paths(&["0-ignored", "z-ignored"])], 3);
    let over = bounded([paths(&["c", "b", "a"]), paths(&[]), paths(&["0-ignored"])], 2);
    let new = bounded([paths(&["m"]), paths(&["a-new", "z-new"]), paths(&["0-ignored"])], 2);

    assert_eq!(roomy, (paths(&["a", "b", "c"]), false));
    assert_eq!(full, (paths(&["0-ignored", "a", "b"]), true), "the files git tracks stay");
    assert_eq!(over, (paths(&["a", "b"]), true));
    assert_eq!(new, (paths(&["a-new", "m"]), true), "and stay before new ones, which stay before ignored ones");
}

#[spec_link::spec(
    "files/all-files.md",
    "a-worktree-with-too-many-files-to-list-shows-only-some-of-them-with-a-note-above-the-list-that-says-so"
)]
#[test]
fn a_worktree_lists_at_most_50_000_files() {
    let paths: Vec<String> = (0..50_001).map(|n| format!("{n:05}.txt")).collect();

    let (kept, truncated) = bounded([paths], MAX_FILES);

    assert_eq!((kept.len(), truncated), (50_000, true));
}

/// The files git tracks are `.gitignore` and `a.txt`.
#[spec_link::spec(
    "files/all-files.md",
    "a-worktree-with-too-many-files-to-list-shows-only-some-of-them-with-a-note-above-the-list-that-says-so"
)]
#[tokio::test]
async fn a_worktree_past_its_limit_leaves_out_ignored_files_and_then_new_ones() {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    std::fs::write(repo.join(".git/info/exclude"), "*.log\n").unwrap();
    std::fs::write(repo.join("new.txt"), "new\n").unwrap();
    std::fs::write(repo.join("debug.log"), "log\n").unwrap();

    let all = list_up_to(&given(), &repo, 4).await.unwrap();
    let no_ignored = list_up_to(&given(), &repo, 3).await.unwrap();
    let tracked = list_up_to(&given(), &repo, 2).await.unwrap();

    assert_eq!(all.paths, [".gitignore", "a.txt", "debug.log", "new.txt"]);
    assert!(!all.truncated);
    assert_eq!(no_ignored.paths, [".gitignore", "a.txt", "new.txt"], "the ignored file goes first");
    assert!(no_ignored.truncated);
    assert_eq!(tracked.paths, [".gitignore", "a.txt"], "then the new one");
    assert!(tracked.truncated);
}

#[spec_link::spec(
    "files/all-files.md",
    "a-worktree-with-too-many-files-to-list-shows-only-some-of-them-with-a-note-above-the-list-that-says-so"
)]
#[test]
fn a_folder_past_its_limit_says_so() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("target/debug")).unwrap();
    for name in ["a", "b"] {
        std::fs::write(dir.path().join("target").join(name), name).unwrap();
    }

    let all = read_folder_up_to(dir.path(), "target", 3).unwrap();
    let some = read_folder_up_to(dir.path(), "target", 2).unwrap();

    assert_eq!((all.paths.len() + all.folders.len(), all.truncated), (3, false));
    assert_eq!(
        (some.folders, some.paths, some.truncated),
        (vec!["target/debug".to_string()], vec!["target/a".to_string()], true)
    );
}

#[spec_link::spec(
    "files/all-files.md",
    "a-folder-git-ignores-whole-such-as-target-or-node-modules-is-read-only-when-it-s-opened",
    unconfirmed
)]
#[test]
fn a_folder_reads_as_what_s_directly_in_it() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("target");
    std::fs::create_dir_all(target.join("debug/deps")).unwrap();
    std::fs::create_dir_all(target.join(".git")).unwrap();
    std::fs::write(target.join("debug/app"), "binary").unwrap();
    std::fs::write(target.join("CACHEDIR.TAG"), "tag").unwrap();
    std::os::unix::fs::symlink(target.join("debug"), target.join("latest")).unwrap();

    let files = read_folder(dir.path(), "target").unwrap();

    assert_eq!(files.paths, ["target/CACHEDIR.TAG"]);
    assert_eq!(files.folders, ["target/debug", "target/latest"], "a link to a folder too, and no .git");
    assert_eq!(read_folder(dir.path(), "target/debug").unwrap().folders, ["target/debug/deps"]);
}

#[test]
fn a_folder_outside_the_worktree_isn_t_read() {
    let dir = tempfile::tempdir().unwrap();
    let worktree = dir.path().join("worktree");
    std::fs::create_dir_all(&worktree).unwrap();
    std::os::unix::fs::symlink(dir.path(), worktree.join("up")).unwrap();

    assert_eq!(read_folder(&worktree, "up").unwrap_err().code, ErrorCode::InvalidRequest);
    assert_eq!(read_folder(&worktree, "..").unwrap_err().code, ErrorCode::InvalidRequest);
}
