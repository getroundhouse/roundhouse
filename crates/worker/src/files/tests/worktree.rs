//! Listing the worktree's files and folders, and reading a file as the worktree holds it.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use protocol::attachment::{AttachmentBytes, MediaType};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{ByteRange, FileContents, FileRange, FileVersion};

use super::super::contents::{Held, MOST_READS, read_now, read_once, until_still};
use super::super::{MAX_IMAGE_BYTES, MAX_TEXT_BYTES, bounded, list, read, read_folder, read_range};
use super::support::{PNG, from_the_worktree, image, text};
use crate::git::tests::{new_repo, run};
use crate::settling::QUIET;
use crate::testing::given;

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

#[test]
fn a_folder_reads_as_what_s_directly_in_it() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("target");
    std::fs::create_dir_all(target.join("debug/deps")).unwrap();
    std::fs::create_dir_all(target.join(".git")).unwrap();
    std::fs::write(target.join("debug/app"), "binary").unwrap();
    std::fs::write(target.join("CACHEDIR.TAG"), "tag").unwrap();
    std::os::unix::fs::symlink(target.join("debug"), target.join("latest")).unwrap();

    let files = read_folder(dir.path(), "target", "target").unwrap();

    assert_eq!(files.paths, ["target/CACHEDIR.TAG"]);
    assert_eq!(files.folders, ["target/debug", "target/latest"], "a link to a folder too, and no .git");
    assert_eq!(read_folder(dir.path(), "target/debug", "target/debug").unwrap().folders, ["target/debug/deps"]);
}

#[test]
fn a_folder_outside_the_worktree_isn_t_read() {
    let dir = tempfile::tempdir().unwrap();
    let worktree = dir.path().join("worktree");
    std::fs::create_dir_all(&worktree).unwrap();
    std::os::unix::fs::symlink(dir.path(), worktree.join("up")).unwrap();

    assert_eq!(read_folder(&worktree, "up", "up").unwrap_err().code, ErrorCode::InvalidRequest);
    assert_eq!(read_folder(&worktree, "..", "..").unwrap_err().code, ErrorCode::InvalidRequest);
}

/// A read with `read_once`, counting reads, which does `then` after each with how many there have been.
fn counted(
    reads: &Arc<AtomicUsize>,
    then: impl Fn(usize) + Send + Sync + 'static,
) -> impl Fn(&std::fs::File, &str) -> Result<Held, ApiError> + Send + Sync + 'static {
    let reads = Arc::clone(reads);
    move |opened, path| {
        let held = read_once(opened, path);
        then(reads.fetch_add(1, Ordering::SeqCst) + 1);
        held
    }
}

/// Reads `a.txt` in `dir` as [`read`] does, with `read`, and says how long it took on tokio's clock.
async fn read_by(
    dir: &Path,
    read: impl Fn(&std::fs::File, &str) -> Result<Held, ApiError> + Send + Sync + 'static,
) -> ((FileContents, bool), Duration) {
    let (dir, started) = (dir.to_path_buf(), tokio::time::Instant::now());
    let read = until_still(move || read_now(&dir, &"a.txt".into(), &read)).await.unwrap();
    (read, started.elapsed())
}

/// The file is written between the two looks at its size and modified time, as an agent's write a read comes in the
/// middle of, so it's read again once a write under way could end, and what's sent is the file as it then holds
/// still.
#[tokio::test(start_paused = true)]
async fn a_file_that_changes_as_it_s_read_is_read_again_after_a_pause() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.txt");
    std::fs::write(&file, "").unwrap();
    let reads = Arc::new(AtomicUsize::new(0));
    let written_once = counted(&reads, move |read| {
        if read == 1 {
            std::fs::write(&file, "written\n").unwrap();
        }
    });

    let (read, took) = read_by(dir.path(), written_once).await;

    assert_eq!((reads.load(Ordering::SeqCst), took), (2, QUIET));
    assert_eq!(read, (from_the_worktree(text("written\n")), true));
}

/// A rename over the path, as an editor saves, or a checkout's new file in place of the old, leaves the file read as
/// it was, so only that the path names another file says it changed.
#[tokio::test(start_paused = true)]
async fn a_file_replaced_as_it_s_read_is_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let (file, beside) = (dir.path().join("a.txt"), dir.path().join("a.txt.new"));
    std::fs::write(&file, "one\n").unwrap();
    let reads = Arc::new(AtomicUsize::new(0));
    let replaced_once = counted(&reads, move |read| {
        if read == 1 {
            std::fs::write(&beside, "two\n").unwrap();
            std::fs::rename(&beside, &file).unwrap();
        }
    });

    let (read, _) = read_by(dir.path(), replaced_once).await;

    assert_eq!(reads.load(Ordering::SeqCst), 2);
    assert_eq!(read, (from_the_worktree(text("two\n")), true));
}

/// It's sent as it was read last, with the version of what's sent, so the app, which compares that with the summary's,
/// reads it again.
#[tokio::test(start_paused = true)]
async fn a_file_that_won_t_hold_still_is_sent_as_read_last_with_its_version() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.txt");
    std::fs::write(&file, "").unwrap();
    let reads = Arc::new(AtomicUsize::new(0));
    let always_written = counted(&reads, move |read| std::fs::write(&file, "more\n".repeat(read)).unwrap());

    let (read, took) = read_by(dir.path(), always_written).await;

    let pauses = u32::try_from(MOST_READS - 1).unwrap();
    assert_eq!((reads.load(Ordering::SeqCst), took), (MOST_READS, QUIET * pauses));
    assert_eq!(read, (from_the_worktree(text(&"more\n".repeat(MOST_READS - 1))), false));
}

#[tokio::test]
async fn a_file_reads_as_its_text() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("notes.md"), "one\ntwo\n").unwrap();
    std::fs::write(dir.path().join("latin.txt"), b"caf\xe9\n").unwrap();

    assert_eq!(read(dir.path(), "notes.md").await.unwrap(), from_the_worktree(text("one\ntwo\n")));
    let latin = FileContents::Text { text: "caf\u{fffd}\n".to_string(), version: Some(FileVersion::of(b"caf\xe9\n")) };
    assert_eq!(read(dir.path(), "latin.txt").await.unwrap(), latin, "versioned by its bytes");
}

/// So a client that compares them reads again only where the file changed.
#[cfg(unix)]
#[tokio::test]
async fn a_file_read_has_the_version_a_summary_gives_it_and_one_through_a_link_has_none() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("notes.md"), "one\ntwo\n").unwrap();
    std::fs::write(dir.path().join("shot.png"), PNG).unwrap();
    std::os::unix::fs::symlink("notes.md", dir.path().join("link.md")).unwrap();
    let summarized = |path| crate::git::version_now(dir.path(), path);

    for path in ["notes.md", "shot.png"] {
        let read = read(dir.path(), path).await.unwrap();
        assert_eq!(read.version(), summarized(path).as_ref(), "{path}");
        assert!(read.version().is_some(), "{path}");
    }
    let through_a_link = read(dir.path(), "link.md").await.unwrap();
    assert_eq!(through_a_link.version(), None, "a summary versions the link");
}

#[tokio::test]
async fn a_file_that_isn_t_text_or_is_too_big_says_so_rather_than_sending_it() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("app.bin"), b"\x7fELF\x02\x01\x01\0\0\0").unwrap();
    let big = std::fs::File::create(dir.path().join("big.log")).unwrap();
    big.set_len(MAX_TEXT_BYTES + 1).unwrap();

    assert_eq!(read(dir.path(), "app.bin").await.unwrap(), FileContents::Binary);
    assert_eq!(read(dir.path(), "big.log").await.unwrap(), FileContents::TooBig { bytes: MAX_TEXT_BYTES + 1 });
}

#[tokio::test]
async fn a_file_as_big_as_the_limit_is_sent() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("full.txt"), "a".repeat(usize::try_from(MAX_TEXT_BYTES).unwrap())).unwrap();

    let read = read(dir.path(), "full.txt").await.unwrap();

    assert!(matches!(read, FileContents::Text { text, .. } if text.len() as u64 == MAX_TEXT_BYTES));
}

#[tokio::test]
async fn an_image_is_sent_whole_by_what_it_starts_with() {
    let dir = tempfile::tempdir().unwrap();
    let mut shot = PNG.to_vec();
    shot.resize(usize::try_from(MAX_TEXT_BYTES).unwrap() + 1, 7);
    std::fs::write(dir.path().join("shot"), &shot).unwrap();
    std::fs::write(dir.path().join("not.png"), "text\n").unwrap();
    let huge = std::fs::File::create(dir.path().join("huge.png")).unwrap();
    std::io::Write::write_all(&mut &huge, PNG).unwrap();
    huge.set_len(MAX_IMAGE_BYTES + 1).unwrap();

    assert_eq!(read(dir.path(), "shot").await.unwrap(), from_the_worktree(image(shot)));
    assert_eq!(read(dir.path(), "not.png").await.unwrap(), from_the_worktree(text("text\n")));
    assert_eq!(read(dir.path(), "huge.png").await.unwrap(), FileContents::TooBig { bytes: MAX_IMAGE_BYTES + 1 });
}

#[tokio::test]
async fn a_video_is_read_in_parts() {
    let dir = tempfile::tempdir().unwrap();
    let webm = protocol::fixtures::webm(1000);
    std::fs::write(dir.path().join("board.webm"), &webm).unwrap();
    let bytes = u64::try_from(webm.len()).unwrap();
    let part = |start, length| read_range(dir.path(), "board.webm", ByteRange::new(start, length).unwrap()).unwrap();

    assert_eq!(
        read(dir.path(), "board.webm").await.unwrap(),
        FileContents::Video { media_type: MediaType::Webm, bytes }
    );
    assert_eq!(part(4, 8), FileRange { start: 4, data: AttachmentBytes::new(webm[4..12].to_vec()), file_bytes: bytes });
    assert_eq!(part(bytes - 2, 8).data.as_slice(), &webm[webm.len() - 2..], "up to the end");
    assert!(part(bytes + 1, 8).data.is_empty(), "past the end");
    assert_eq!(
        read_range(dir.path(), "../board.webm", ByteRange::new(0, 8).unwrap()).unwrap_err().code,
        ErrorCode::InvalidRequest,
        "a path no list would give, as a whole read refuses it"
    );
}

#[tokio::test]
async fn a_path_no_list_would_give_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/a.txt"), "a").unwrap();

    assert_eq!(read(dir.path(), "src/./a.txt").await.unwrap_err().code, ErrorCode::InvalidRequest);
    assert_eq!(read_folder(dir.path(), "src/", "src/").unwrap_err().code, ErrorCode::InvalidRequest);
}

/// Nothing is read through a link that leads out of it.
#[cfg(unix)]
#[tokio::test]
async fn nothing_outside_the_worktree_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let worktree = dir.path().join("worktree");
    std::fs::create_dir_all(&worktree).unwrap();
    std::fs::write(dir.path().join("outside.txt"), "secret").unwrap();
    std::os::unix::fs::symlink(dir.path().join("outside.txt"), worktree.join("inside.txt")).unwrap();

    let refused = read(&worktree, "inside.txt").await.unwrap_err();

    assert_eq!(refused.code, ErrorCode::InvalidRequest);
}
