//! What the worker adds to applying a patch, which `patching`'s tests have: which files it patches, and how it writes.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{FilePatched, MAX_TEXT_BYTES, TextHash};

use super::super::contents::{Held, MOST_READS, read_once};
use super::{patch, patch_read_by};
use crate::settling::QUIET;

/// Makes the second of three lines `2`, for a text whose lines end as `ending`.
fn second(ending: &str) -> String {
    format!("@@ -1,3 +1,3 @@\n one{ending}-two{ending}+2{ending} three{ending}")
}

async fn patched(worktree: &Path, path: &str, made_from: &str) -> Result<FilePatched, ErrorCode> {
    patch(worktree, path, &second("\n"), &TextHash::of(made_from)).await.map_err(|e| e.code)
}

/// Whatever is in the folder, so a file left from writing would be seen.
fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> =
        std::fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
    names.sort_unstable();
    names
}

/// A read with `read_once`, counting reads, which writes `a.txt` in `dir` after each with what `written` gives for how
/// many there have been, if anything.
fn writing_after(
    dir: &Path,
    reads: &Arc<AtomicUsize>,
    written: impl Fn(usize) -> Option<String> + Send + Sync + 'static,
) -> impl Fn(&std::fs::File, &str) -> Result<Held, ApiError> + Send + Sync + 'static {
    let (file, reads) = (dir.join("a.txt"), Arc::clone(reads));
    move |opened, path| {
        let held = read_once(opened, path);
        if let Some(text) = written(reads.fetch_add(1, Ordering::SeqCst) + 1) {
            std::fs::write(&file, text).unwrap();
        }
        held
    }
}

/// Another writer changes the file between the two looks at its size and modified time each time it's read, so the
/// patch isn't written over part of that write, and the app reads the file and saves again.
#[tokio::test(start_paused = true)]
async fn a_patch_to_a_file_that_won_t_hold_still_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "one\ntwo\nthree\n").unwrap();
    let reads = Arc::new(AtomicUsize::new(0));
    let more = |reads: usize| format!("one\ntwo\nthree\n{}", "more\n".repeat(reads));
    let always_written = writing_after(dir.path(), &reads, move |read| Some(more(read)));
    let started = tokio::time::Instant::now();

    let made_from = TextHash::of("one\ntwo\nthree\n");
    let reply = patch_read_by(dir.path(), "a.txt", &second("\n"), &made_from, always_written).await;

    assert_eq!(reply.map_err(|e| e.code), Ok(FilePatched::NotApplied));
    let pauses = u32::try_from(MOST_READS - 1).unwrap();
    assert_eq!((reads.load(Ordering::SeqCst), started.elapsed()), (MOST_READS, QUIET * pauses));
    assert_eq!(std::fs::read_to_string(dir.path().join("a.txt")).unwrap(), more(MOST_READS));
}

/// It's read again once it holds still, and patched as it then is, keeping the other write.
#[tokio::test(start_paused = true)]
async fn a_patch_to_a_file_that_changes_once_as_it_s_read_is_made_over_it_as_it_then_holds_still() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "one\ntwo\nthree\n").unwrap();
    let reads = Arc::new(AtomicUsize::new(0));
    let written_once = writing_after(dir.path(), &reads, |read| (read == 1).then(|| "one\ntwo\nthree\nfour\n".into()));

    let made_from = TextHash::of("one\ntwo\nthree\n");
    let reply = patch_read_by(dir.path(), "a.txt", &second("\n"), &made_from, written_once).await;

    assert_eq!(reply.map_err(|e| e.code), Ok(FilePatched::AppliedOverChanges));
    assert_eq!(std::fs::read_to_string(dir.path().join("a.txt")).unwrap(), "one\n2\nthree\nfour\n");
}

#[tokio::test]
async fn a_patch_that_applies_replaces_the_file_with_its_lines_as_they_were_elsewhere() {
    let dir = tempfile::tempdir().unwrap();
    let crlf = "one\r\ntwo\r\nthree\r\nfour";
    std::fs::write(dir.path().join("a.txt"), format!("zero\r\n{crlf}")).unwrap();

    let reply = patch(dir.path(), "a.txt", &second("\r\n"), &TextHash::of(crlf)).await.unwrap();

    assert_eq!(reply, FilePatched::AppliedOverChanges);
    assert_eq!(std::fs::read_to_string(dir.path().join("a.txt")).unwrap(), "zero\r\none\r\n2\r\nthree\r\nfour");
    assert_eq!(names(dir.path()), ["a.txt"], "and leaves nothing beside it");
}

/// So the summary after a save costs its client no read.
#[tokio::test]
async fn a_save_gives_the_version_a_summary_gives_what_it_wrote() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "one\ntwo\nthree\n").unwrap();

    let reply = patched(dir.path(), "a.txt", "one\ntwo\nthree\n").await;

    let summarized = crate::git::version_now(dir.path(), "a.txt");
    assert_eq!(reply, Ok(FilePatched::Applied { version: summarized.clone() }));
    assert!(summarized.is_some());
}

#[tokio::test]
async fn a_patch_that_doesn_t_apply_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.txt");
    std::fs::write(&file, "one\nTWO\nthree\n").unwrap();
    let modified = std::fs::metadata(&file).unwrap().modified().unwrap();

    let reply = patched(dir.path(), "a.txt", "one\ntwo\nthree\n").await;

    assert_eq!(reply, Ok(FilePatched::NotApplied));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "one\nTWO\nthree\n");
    assert_eq!(std::fs::metadata(&file).unwrap().modified().unwrap(), modified);
}

#[cfg(unix)]
#[tokio::test]
async fn a_patched_file_keeps_its_mode_and_a_link_to_it_stays_a_link() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("run.sh");
    std::fs::write(&script, "one\ntwo\nthree\n").unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o751)).unwrap();
    std::os::unix::fs::symlink("run.sh", dir.path().join("start")).unwrap();

    let reply = patched(dir.path(), "start", "one\ntwo\nthree\n").await;

    assert_eq!(reply, Ok(FilePatched::Applied { version: None }), "as a summary versions the link");
    assert_eq!(std::fs::read_to_string(&script).unwrap(), "one\n2\nthree\n");
    assert_eq!(std::fs::metadata(&script).unwrap().permissions().mode() & 0o7777, 0o751);
    assert!(std::fs::symlink_metadata(dir.path().join("start")).unwrap().is_symlink());
}

#[tokio::test]
async fn a_read_only_file_isn_t_patched() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.txt");
    std::fs::write(&file, "one\ntwo\nthree\n").unwrap();
    let mut permissions = std::fs::metadata(&file).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&file, permissions).unwrap();

    let refused = patched(dir.path(), "a.txt", "one\ntwo\nthree\n").await;

    assert_eq!(refused, Err(ErrorCode::InvalidRequest));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "one\ntwo\nthree\n");
}

/// What's refused of what's found is `patching::save`'s, which its tests have, so these are what the worker finds.
#[tokio::test]
async fn only_a_text_file_a_read_would_send_whole_is_patched() {
    let dir = tempfile::tempdir().unwrap();
    let three = "one\ntwo\nthree\n";
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("a.txt"), three).unwrap();
    std::fs::write(dir.path().join("app.bin"), b"one\0two\nthree\n").unwrap();
    let big = std::fs::File::create(dir.path().join("big.log")).unwrap();
    big.set_len(MAX_TEXT_BYTES + 1).unwrap();

    let refusals = [
        (patched(dir.path(), "missing.txt", three).await, ErrorCode::NotFound),
        (patched(dir.path(), "src", three).await, ErrorCode::InvalidRequest),
        (patched(dir.path(), "src/../a.txt", three).await, ErrorCode::InvalidRequest),
        (patched(dir.path(), "app.bin", three).await, ErrorCode::InvalidRequest),
        (patched(dir.path(), "big.log", three).await, ErrorCode::InvalidRequest),
    ];

    for (i, (refused, code)) in refusals.into_iter().enumerate() {
        assert_eq!(refused, Err(code), "refusal {i}");
    }
    assert_eq!(std::fs::read(dir.path().join("app.bin")).unwrap(), b"one\0two\nthree\n");
}

/// Nothing is patched through a link that leads out of it.
#[cfg(unix)]
#[tokio::test]
async fn a_worktree_link_never_grants_access_to_an_outside_file() {
    let dir = tempfile::tempdir().unwrap();
    let worktree = dir.path().join("worktree");
    std::fs::create_dir_all(&worktree).unwrap();
    std::fs::write(dir.path().join("outside.txt"), "one\ntwo\nthree\n").unwrap();
    std::os::unix::fs::symlink(dir.path().join("outside.txt"), worktree.join("inside.txt")).unwrap();

    let refused = patched(&worktree, "inside.txt", "one\ntwo\nthree\n").await;

    assert_eq!(refused, Err(ErrorCode::InvalidRequest));
    let absolute = worktree.join("inside.txt").to_str().unwrap().to_owned();
    let link = protocol::model::FilePath::Outside { absolute };
    assert_eq!(crate::files::read(&worktree, link.clone()).await.unwrap_err().code, ErrorCode::InvalidRequest);
    let refused = patch(&worktree, link, &second("\n"), &TextHash::of("one\ntwo\nthree\n")).await;
    assert_eq!(refused.unwrap_err().code, ErrorCode::InvalidRequest);
    assert_eq!(std::fs::read_to_string(dir.path().join("outside.txt")).unwrap(), "one\ntwo\nthree\n");
}

#[tokio::test]
async fn an_outside_file_can_be_read_and_saved_only_by_its_explicit_absolute_path() {
    use protocol::model::{FileContents, FilePath};

    use crate::files::read;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("repo");
    std::fs::create_dir(&root).unwrap();
    let file = dir.path().join("notes.md");
    let before = "one\ntwo\nthree\n";
    std::fs::write(&file, before).unwrap();
    let name = file.to_str().unwrap();
    let outside = FilePath::Outside { absolute: name.to_string() };
    assert_eq!(read(&root, outside.clone()).await.unwrap(), FileContents::Text { text: before.into(), version: None });
    let patched = patch(&root, outside, &second("\n"), &TextHash::of(before)).await.unwrap();
    assert_eq!(patched, FilePatched::Applied { version: None });
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "one\n2\nthree\n");
    assert_eq!(read(&root, name).await.unwrap_err().code, ErrorCode::InvalidRequest);
    for path in ["../notes.md", root.to_str().unwrap(), dir.path().to_str().unwrap()] {
        assert_eq!(
            read(&root, FilePath::Outside { absolute: path.into() }).await.unwrap_err().code,
            ErrorCode::InvalidRequest
        );
    }
}
