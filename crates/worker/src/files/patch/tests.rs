//! What the worker adds to applying a patch, which `patching`'s tests have: which files it patches, and how it writes.

use std::path::Path;

use protocol::client::ErrorCode;
use protocol::model::{FilePatched, TextHash};

use super::patch;
use crate::files::MAX_TEXT_BYTES;

/// Makes the second of three lines `2`, for a text whose lines end as `ending`.
fn second(ending: &str) -> String {
    format!("@@ -1,3 +1,3 @@\n one{ending}-two{ending}+2{ending} three{ending}")
}

fn patched(worktree: &Path, path: &str, made_from: &str) -> Result<FilePatched, ErrorCode> {
    patch(worktree, path, &second("\n"), &TextHash::of(made_from)).map_err(|e| e.code)
}

/// Whatever is in the folder, so a file left from writing would be seen.
fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> =
        std::fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
    names.sort_unstable();
    names
}

#[test]
fn a_patch_that_applies_replaces_the_file_with_its_lines_as_they_were_elsewhere() {
    let dir = tempfile::tempdir().unwrap();
    let crlf = "one\r\ntwo\r\nthree\r\nfour";
    std::fs::write(dir.path().join("a.txt"), format!("zero\r\n{crlf}")).unwrap();

    let reply = patch(dir.path(), "a.txt", &second("\r\n"), &TextHash::of(crlf)).unwrap();

    assert_eq!(reply, FilePatched::AppliedOverChanges);
    assert_eq!(std::fs::read_to_string(dir.path().join("a.txt")).unwrap(), "zero\r\none\r\n2\r\nthree\r\nfour");
    assert_eq!(names(dir.path()), ["a.txt"], "and leaves nothing beside it");
}

#[test]
fn a_patch_that_doesn_t_apply_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.txt");
    std::fs::write(&file, "one\nTWO\nthree\n").unwrap();
    let modified = std::fs::metadata(&file).unwrap().modified().unwrap();

    let reply = patched(dir.path(), "a.txt", "one\ntwo\nthree\n");

    assert_eq!(reply, Ok(FilePatched::NotApplied));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "one\nTWO\nthree\n");
    assert_eq!(std::fs::metadata(&file).unwrap().modified().unwrap(), modified);
}

#[cfg(unix)]
#[test]
fn a_patched_file_keeps_its_mode_and_a_link_to_it_stays_a_link() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("run.sh");
    std::fs::write(&script, "one\ntwo\nthree\n").unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o751)).unwrap();
    std::os::unix::fs::symlink("run.sh", dir.path().join("start")).unwrap();

    let reply = patched(dir.path(), "start", "one\ntwo\nthree\n");

    assert_eq!(reply, Ok(FilePatched::Applied));
    assert_eq!(std::fs::read_to_string(&script).unwrap(), "one\n2\nthree\n");
    assert_eq!(std::fs::metadata(&script).unwrap().permissions().mode() & 0o7777, 0o751);
    assert!(std::fs::symlink_metadata(dir.path().join("start")).unwrap().is_symlink());
}

#[test]
fn a_read_only_file_isn_t_patched() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.txt");
    std::fs::write(&file, "one\ntwo\nthree\n").unwrap();
    let mut permissions = std::fs::metadata(&file).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&file, permissions).unwrap();

    let refused = patched(dir.path(), "a.txt", "one\ntwo\nthree\n");

    assert_eq!(refused, Err(ErrorCode::InvalidRequest));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "one\ntwo\nthree\n");
}

#[test]
fn only_a_text_file_a_read_would_send_whole_is_patched() {
    let dir = tempfile::tempdir().unwrap();
    let three = "one\ntwo\nthree\n";
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("a.txt"), three).unwrap();
    std::fs::write(dir.path().join("other.txt"), "one\nTWO\nthree\n").unwrap();
    std::fs::write(dir.path().join("app.bin"), b"one\0two\nthree\n").unwrap();
    std::fs::write(dir.path().join("latin.txt"), b"one\ntwo\ncaf\xe9\n").unwrap();
    let big = std::fs::File::create(dir.path().join("big.log")).unwrap();
    big.set_len(MAX_TEXT_BYTES + 1).unwrap();
    // As big as a read sends, so adding a line makes it bigger.
    let full = format!("one\ntwo\nthree\n{}", "x".repeat(usize::try_from(MAX_TEXT_BYTES).unwrap() - three.len()));
    std::fs::write(dir.path().join("full.txt"), &full).unwrap();
    let longer = patch(dir.path(), "full.txt", "@@ -1,3 +1,4 @@\n+zero\n one\n two\n three\n", &TextHash::of(&full));

    let refusals = [
        (patched(dir.path(), "missing.txt", three), ErrorCode::NotFound),
        (patched(dir.path(), "src", three), ErrorCode::InvalidRequest),
        (patched(dir.path(), "src/../a.txt", three), ErrorCode::InvalidRequest),
        (patched(dir.path(), "app.bin", three), ErrorCode::InvalidRequest),
        (patched(dir.path(), "latin.txt", three), ErrorCode::InvalidRequest),
        (patched(dir.path(), "big.log", three), ErrorCode::InvalidRequest),
        (longer.map_err(|e| e.code), ErrorCode::InvalidRequest),
        (patch(dir.path(), "a.txt", "-two\n+2\n", &TextHash::of(three)).map_err(|e| e.code), ErrorCode::InvalidRequest),
        (patched(dir.path(), "other.txt", "one\nTWO\nthree\n"), ErrorCode::InvalidRequest),
    ];

    for (i, (refused, code)) in refusals.into_iter().enumerate() {
        assert_eq!(refused, Err(code), "refusal {i}");
    }
    assert_eq!(std::fs::read_to_string(dir.path().join("other.txt")).unwrap(), "one\nTWO\nthree\n", "unfit");
    assert_eq!(std::fs::read(dir.path().join("full.txt")).unwrap().len(), full.len());
}

/// Nothing is patched through a link that leads out of it.
#[cfg(unix)]
#[test]
fn nothing_outside_the_worktree_is_patched() {
    let dir = tempfile::tempdir().unwrap();
    let worktree = dir.path().join("worktree");
    std::fs::create_dir_all(&worktree).unwrap();
    std::fs::write(dir.path().join("outside.txt"), "one\ntwo\nthree\n").unwrap();
    std::os::unix::fs::symlink(dir.path().join("outside.txt"), worktree.join("inside.txt")).unwrap();

    let refused = patched(&worktree, "inside.txt", "one\ntwo\nthree\n");

    assert_eq!(refused, Err(ErrorCode::InvalidRequest));
    assert_eq!(std::fs::read_to_string(dir.path().join("outside.txt")).unwrap(), "one\ntwo\nthree\n");
}
