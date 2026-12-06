use crate::testing::given;
use std::path::Path;

use protocol::attachment::{AttachmentBytes, MediaType};
use protocol::client::ErrorCode;
use protocol::model::{ByteRange, CommitId, FileContents, FileRange};

use super::super::{MAX_TEXT_BYTES, read, read_at, read_folder, read_range};
use crate::git::tests::{new_repo, run};

const MIB: u64 = 1024 * 1024;

#[test]
fn a_file_reads_as_its_text() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("notes.md"), "one\ntwo\n").unwrap();
    std::fs::write(dir.path().join("latin.txt"), b"caf\xe9\n").unwrap();

    assert_eq!(read(dir.path(), "notes.md").unwrap(), FileContents::Text { text: "one\ntwo\n".to_string() });
    assert_eq!(read(dir.path(), "latin.txt").unwrap(), FileContents::Text { text: "caf\u{fffd}\n".to_string() });
}

#[spec_link::spec("files.md", "a-file-that-can-t-be-shown-says-why-in-its-place")]
#[test]
fn a_file_that_isn_t_text_or_is_too_big_says_so_rather_than_sending_it() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("app.bin"), b"\x7fELF\x02\x01\x01\0\0\0").unwrap();
    let big = std::fs::File::create(dir.path().join("big.log")).unwrap();
    big.set_len(4 * MIB + 1).unwrap();

    assert_eq!(read(dir.path(), "app.bin").unwrap(), FileContents::Binary);
    assert_eq!(read(dir.path(), "big.log").unwrap(), FileContents::TooBig { bytes: 4 * MIB + 1 });
}

#[spec_link::spec("files.md", "a-file-that-can-t-be-shown-says-why-in-its-place")]
#[test]
fn a_text_file_of_4_mib_is_sent() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("full.txt"), "a".repeat(usize::try_from(4 * MIB).unwrap())).unwrap();

    let read = read(dir.path(), "full.txt").unwrap();

    assert!(matches!(read, FileContents::Text { text } if text.len() as u64 == 4 * MIB));
}

#[spec_link::spec(
    "files/images-and-videos.md",
    "an-image-shows-as-itself-as-big-as-it-is-or-smaller-to-fit-the-tab-never-bigger"
)]
#[test]
fn an_image_is_sent_whole_by_what_it_starts_with() {
    let dir = tempfile::tempdir().unwrap();
    let mut shot = PNG.to_vec();
    shot.resize(usize::try_from(MAX_TEXT_BYTES).unwrap() + 1, 7);
    std::fs::write(dir.path().join("shot"), &shot).unwrap();
    std::fs::write(dir.path().join("not.png"), "text\n").unwrap();
    // Sparse, so they take no room.
    for (name, bytes) in [("full.png", 64 * MIB), ("huge.png", 64 * MIB + 1)] {
        let file = std::fs::File::create(dir.path().join(name)).unwrap();
        std::io::Write::write_all(&mut &file, PNG).unwrap();
        file.set_len(bytes).unwrap();
    }

    assert_eq!(read(dir.path(), "shot").unwrap(), image(shot));
    assert_eq!(read(dir.path(), "not.png").unwrap(), FileContents::Text { text: "text\n".to_string() });
    let full = read(dir.path(), "full.png").unwrap();
    assert!(
        matches!(&full, FileContents::Image { data, .. } if data.as_slice().len() as u64 == 64 * MIB),
        "64 MiB is sent"
    );
    assert_eq!(read(dir.path(), "huge.png").unwrap(), FileContents::TooBig { bytes: 64 * MIB + 1 });
}

#[spec_link::spec(
    "files/images-and-videos.md",
    "a-webm-video-in-vp8-or-vp9-in-8-bits-plays-in-the-tab-as-one-in-a-reply-does"
)]
#[test]
fn a_video_is_read_in_parts() {
    let dir = tempfile::tempdir().unwrap();
    let webm = protocol::fixtures::webm(1000);
    std::fs::write(dir.path().join("board.webm"), &webm).unwrap();
    let bytes = u64::try_from(webm.len()).unwrap();
    let part = |start, length| read_range(dir.path(), "board.webm", ByteRange::new(start, length).unwrap()).unwrap();

    assert_eq!(read(dir.path(), "board.webm").unwrap(), FileContents::Video { media_type: MediaType::Webm, bytes });
    assert_eq!(part(4, 8), FileRange { start: 4, data: AttachmentBytes::new(webm[4..12].to_vec()), file_bytes: bytes });
    assert_eq!(part(bytes - 2, 8).data.as_slice(), &webm[webm.len() - 2..], "up to the end");
    assert!(part(bytes + 1, 8).data.is_empty(), "past the end");
    assert_eq!(
        read_range(dir.path(), "../board.webm", ByteRange::new(0, 8).unwrap()).unwrap_err().code,
        ErrorCode::InvalidRequest,
        "a path no list would give, as a whole read refuses it"
    );
}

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

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

fn image(data: Vec<u8>) -> FileContents {
    FileContents::Image { media_type: MediaType::Png, data: AttachmentBytes::new(data) }
}

fn text(text: &str) -> FileContents {
    FileContents::Text { text: text.to_string() }
}

fn commit_all(repo: &Path) -> CommitId {
    run(repo, &["add", "."]);
    run(repo, &["commit", "-qm", "files"]);
    CommitId::from(run(repo, &["rev-parse", "HEAD"]))
}

#[test]
fn a_path_no_list_would_give_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/a.txt"), "a").unwrap();

    assert_eq!(read(dir.path(), "src/./a.txt").unwrap_err().code, ErrorCode::InvalidRequest);
    assert_eq!(read_folder(dir.path(), "src/").unwrap_err().code, ErrorCode::InvalidRequest);
}

/// Nothing is read through a link that leads out of it.
#[cfg(unix)]
#[test]
fn nothing_outside_the_worktree_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let worktree = dir.path().join("worktree");
    std::fs::create_dir_all(&worktree).unwrap();
    std::fs::write(dir.path().join("outside.txt"), "secret").unwrap();
    std::os::unix::fs::symlink(dir.path().join("outside.txt"), worktree.join("inside.txt")).unwrap();

    let refused = read(&worktree, "inside.txt").unwrap_err();

    assert_eq!(refused.code, ErrorCode::InvalidRequest);
}
