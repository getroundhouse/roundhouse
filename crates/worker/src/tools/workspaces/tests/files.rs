//! The files a start carries are read from the asking worktree, whole, or the start is refused before the hub is asked.

use std::path::Path;

use protocol::attachment::{MediaType, NewAttachment};
use protocol::client::{ApiError, ErrorCode};
use protocol::worker::{StartWorkspace, WorkerAsk};
use serde_json::json;
use tokio::sync::mpsc;

use super::super::calls::start;
use super::super::files::{Limits, read};
use super::calls::{called_in, caller, params};
use crate::asks::Asks;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";

/// A worktree holding `files`, in a new folder with `outside.log` beside it.
fn worktree_with(files: &[(&str, &[u8])]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("outside.log"), "secret").unwrap();
    for (path, bytes) in files {
        let path = dir.path().join("worktree").join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    dir
}

fn worktree(dir: &tempfile::TempDir) -> std::path::PathBuf {
    dir.path().join("worktree")
}

/// Why reading `paths` in `worktree` within `limits` is refused.
async fn refused(worktree: &Path, paths: &[&str], limits: Limits) -> String {
    let paths = paths.iter().map(ToString::to_string).collect();
    read(worktree, paths, limits).await.expect_err("refused")
}

/// Its name is the last part of its path, and its kind is the one its bytes have, whatever its name says.
#[tokio::test]
async fn each_file_named_is_read_into_the_ask_once_with_its_name_kind_and_bytes_under_a_new_id() {
    let dir = worktree_with(&[("logs/parser.log", b"panic\n"), ("shots/error.png", PNG), ("data.txt", b"\x00\x01")]);
    let png = worktree(&dir).join("shots/error.png").display().to_string();
    let named = json!({ "prompt": "Fix it", "files": ["logs/parser.log", png, "data.txt", "logs/../logs/parser.log"] });
    let answer = Err(ApiError::new(ErrorCode::InvalidRequest, "no"));

    let (_, _, asked) = called_in(&worktree(&dir), &named, answer).await;

    let WorkerAsk::StartWorkspace(StartWorkspace { attachments, .. }) = asked else { panic!("{asked:?}") };
    let read: Vec<_> = attachments
        .iter()
        .map(|NewAttachment { attachment, data }| {
            (attachment.name.as_str(), attachment.media_type, attachment.size_bytes, data.as_slice())
        })
        .collect();
    assert_eq!(
        read,
        [
            ("parser.log", MediaType::Text, 6, b"panic\n".as_slice()),
            ("error.png", MediaType::Png, 12, PNG),
            ("data.txt", MediaType::Other, 2, b"\x00\x01".as_slice()),
        ]
    );
    let ids: Vec<_> = attachments.iter().map(|file| file.attachment.id.as_str()).collect();
    assert!(ids.iter().all(|id| uuid::Uuid::parse_str(id).is_ok()), "{ids:?}");
    assert!(ids[0] != ids[1] && ids[1] != ids[2], "{ids:?}");
}

/// Within the limits each is given, which are a start's but where a test would have to write 100 MB.
#[tokio::test]
async fn a_file_the_start_cant_carry_is_refused_in_words_the_agent_can_act_on() {
    let dir = worktree_with(&[("logs/parser.log", b"0123456789"), ("logs/empty.log", b"")]);
    let worktree = worktree(&dir);
    let (roomy, small) = (Limits::OF_A_START, Limits { file_bytes: 8, together_bytes: 12 });
    let outside = dir.path().join("outside.log").display().to_string();

    let refusals = [
        (refused(&worktree, &["../outside.log"], roomy).await, "../outside.log isn't in the worktree".to_string()),
        (refused(&worktree, &[outside.as_str()], roomy).await, format!("{outside} isn't in the worktree")),
        (refused(&worktree, &["logs/missing.log"], roomy).await, "logs/missing.log isn't there".to_string()),
        (refused(&worktree, &["logs"], roomy).await, "logs isn't a file".to_string()),
        (refused(&worktree, &["logs/empty.log"], roomy).await, "logs/empty.log is empty".to_string()),
        (
            refused(&worktree, &["logs/parser.log"], small).await,
            "logs/parser.log is bigger than 8 bytes, the most a file can be".to_string(),
        ),
    ];

    for (said, expected) in refusals {
        assert_eq!(said, expected);
    }
}

/// Counting every file named, past the one that went over, and each once.
#[tokio::test]
async fn files_that_come_to_more_than_a_start_carries_are_refused_saying_how_much_they_come_to() {
    let dir = worktree_with(&[("a.log", b"123456"), ("b.log", b"1234567"), ("c.log", b"12345")]);
    let limits = Limits { file_bytes: 8, together_bytes: 12 };

    let said = refused(&worktree(&dir), &["a.log", "b.log", "a.log", "c.log", "b.log"], limits).await;

    assert_eq!(
        said,
        "the files come to 18 bytes, and a start can carry at most 12 bytes. Leave some out, or commit them and start \
         from that commit with base"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn a_file_reached_through_a_link_out_of_the_worktree_is_refused() {
    let dir = worktree_with(&[]);
    std::fs::create_dir_all(worktree(&dir)).unwrap();
    std::os::unix::fs::symlink(dir.path().join("outside.log"), worktree(&dir).join("link.log")).unwrap();

    let said = refused(&worktree(&dir), &["link.log"], Limits::OF_A_START).await;

    assert_eq!(said, "link.log isn't in the worktree");
}

/// As for any refusal, after what didn't happen.
#[tokio::test]
async fn a_start_with_a_file_it_cant_carry_asks_the_hub_nothing() {
    let dir = worktree_with(&[("logs/parser.log", b"panic\n")]);
    let (frames, mut sent) = mpsc::channel(8);
    let asks = Asks::new(frames);
    let named = json!({ "prompt": "Fix it", "files": ["logs/parser.log", "logs/missing.log"] });

    let called = start(&asks, &caller(&worktree(&dir)), &params(&named)).await;

    assert!(called.is_error);
    let error: serde_json::Value = serde_json::from_str(&called.text).unwrap();
    assert_eq!(error["code"], "invalid_input");
    assert_eq!(error["message"], "Roundhouse didn't start a workspace: logs/missing.log isn't there.");
    assert!(sent.try_recv().is_err(), "the hub wasn't asked");
}
