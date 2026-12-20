use protocol::client::{ClientRequest, ClientResponse, files};
use protocol::frame;
use protocol::model::{FilePatched, FilePath, FileVersion, TextHash};
use protocol::worker::{self, WorkerRequest, WorkerResponse};

use super::{answered, asked};
use crate::worker_calls::{answered as worker_answered, asked as worker_asked};

const PATCH: &str = "@@ -1 +1 @@\n-one\n+1\n";

/// Two builds have to hash a text the same, so a hash is pinned here as a value.
#[test]
fn a_text_s_hash_is_the_sha_1_of_its_utf_8() {
    assert_eq!(TextHash::of("one\n").as_str(), "c7059bb19433cc3cabaa6236c83d56668a843dd2");
}

/// A save's reply and a read's give the version a summary gives a file, so it's pinned as git's ID of the blob.
#[test]
fn a_file_s_version_is_git_s_id_of_its_bytes() {
    assert_eq!(FileVersion::of(b"one\n").as_str(), "5626abf0f72e58d7a153368ba57db4c673c0e171");
}

#[test]
fn a_patch_to_a_file_and_what_became_of_it_keep_their_form() {
    let fields = r#""patch":"@@ -1 +1 @@\n-one\n+1\n","made_from":"c7059bb19433cc3cabaa6236c83d56668a843dd2""#;
    for (file, form) in [
        ("a.rs".into(), r#""a.rs""#),
        (FilePath::Outside { absolute: "/notes.md".into() }, r#"{"absolute":"/notes.md"}"#),
    ] {
        let made_from = TextHash::of("one\n");
        let patch = files::WorkspaceFilePatch { id: "w".into(), path: file.clone(), patch: PATCH.into(), made_from };
        let to_worker =
            worker::FilePatch { path: "/w".into(), file, patch: PATCH.into(), made_from: TextHash::of("one\n") };
        asked(
            ClientRequest::WorkspaceFilePatch(patch),
            &format!(r#"{{"method":"workspace_file_patch","id":"w","path":{form},{fields}}}"#),
        );
        worker_asked(
            WorkerRequest::FilePatch(to_worker),
            &format!(r#"{{"method":"file_patch","path":"/w","file":{form},{fields}}}"#),
        );
    }
    let version = Some(FileVersion::of(b"1\n"));
    for (patched, outcome) in [
        (FilePatched::Applied { version }, r#""applied","version":"d00491fd7e5bb6fa28c517a0bb32b8b506539d4d""#),
        (FilePatched::Applied { version: None }, r#""applied""#),
        (FilePatched::AppliedOverChanges, r#""applied_over_changes""#),
        (FilePatched::NotApplied, r#""not_applied""#),
    ] {
        answered(
            ClientResponse::FilePatched(patched.clone()),
            &format!(r#"{{"result":"file_patched","outcome":{outcome}}}"#),
        );
        worker_answered(
            WorkerResponse::FilePatched(patched),
            &format!(r#"{{"result":"file_patched","outcome":{outcome}}}"#),
        );
    }
}

/// The version came after the reply, so a peer from before it reads a reply with one as applied, as it always has.
#[test]
fn a_save_s_version_is_read_past_by_a_peer_from_before_it() {
    #[derive(serde::Deserialize, Debug, PartialEq)]
    #[serde(tag = "outcome", rename_all = "snake_case")]
    enum Before {
        Applied,
    }
    #[derive(serde::Deserialize, Debug, PartialEq)]
    #[serde(tag = "result", rename_all = "snake_case")]
    enum Reply {
        FilePatched(Before),
    }

    let read: Reply =
        serde_json::from_str(r#"{"result":"file_patched","outcome":"applied","version":"d004"}"#).unwrap();

    assert_eq!(read, Reply::FilePatched(Before::Applied));
}

/// As with a save's reply, a peer from before reads a read's reply with a version, or with whether git ignores the
/// file, as the text it always has.
#[test]
fn what_a_read_says_beside_its_text_is_read_past_by_a_peer_from_before_it() {
    #[derive(serde::Deserialize, Debug, PartialEq)]
    #[serde(tag = "kind", rename_all = "snake_case")]
    enum Before {
        Text { text: String },
    }
    #[derive(serde::Deserialize, Debug, PartialEq)]
    #[serde(tag = "result", rename_all = "snake_case")]
    enum Reply {
        FileContents(Before),
    }

    let sent = r#"{"result":"file_contents","kind":"text","text":"one","version":"43dd","ignored":true}"#;
    let read: Reply = serde_json::from_str(sent).unwrap();

    assert_eq!(read, Reply::FileContents(Before::Text { text: "one".into() }));
}

#[test]
fn what_a_newer_worker_says_became_of_a_patch_reads_as_unknown() {
    let reply: ClientResponse = frame::decode(br#"{"result":"file_patched","outcome":"merged_by_hand"}"#).unwrap();

    assert_eq!(reply, ClientResponse::FilePatched(FilePatched::Unknown));
}
