use protocol::client::{ClientRequest, ClientResponse, files};
use protocol::frame;
use protocol::model::{FilePatched, TextHash};
use protocol::worker::{self, WorkerRequest, WorkerResponse};

use super::{answered, asked};
use crate::worker_calls::{answered as worker_answered, asked as worker_asked};

const PATCH: &str = "@@ -1 +1 @@\n-one\n+1\n";

/// Two builds have to hash a text the same, so a hash is pinned here as a value.
#[test]
fn a_text_s_hash_is_the_sha_1_of_its_utf_8() {
    assert_eq!(TextHash::of("one\n").as_str(), "c7059bb19433cc3cabaa6236c83d56668a843dd2");
}

#[test]
fn a_patch_to_a_file_and_what_became_of_it_keep_their_form() {
    let made_from = TextHash::of("one\n");
    let patch = files::WorkspaceFilePatch { id: "w".into(), path: "a.rs".into(), patch: PATCH.into(), made_from };
    let to_worker = worker::FilePatch {
        path: "/w".into(),
        file: "a.rs".into(),
        patch: PATCH.into(),
        made_from: TextHash::of("one\n"),
    };
    let fields = r#""patch":"@@ -1 +1 @@\n-one\n+1\n","made_from":"c7059bb19433cc3cabaa6236c83d56668a843dd2""#;

    asked(
        ClientRequest::WorkspaceFilePatch(patch),
        &format!(r#"{{"method":"workspace_file_patch","id":"w","path":"a.rs",{fields}}}"#),
    );
    worker_asked(
        WorkerRequest::FilePatch(to_worker),
        &format!(r#"{{"method":"file_patch","path":"/w","file":"a.rs",{fields}}}"#),
    );
    for (patched, outcome) in [
        (FilePatched::Applied, "applied"),
        (FilePatched::AppliedOverChanges, "applied_over_changes"),
        (FilePatched::NotApplied, "not_applied"),
    ] {
        answered(
            ClientResponse::FilePatched(patched),
            &format!(r#"{{"result":"file_patched","outcome":"{outcome}"}}"#),
        );
        worker_answered(
            WorkerResponse::FilePatched(patched),
            &format!(r#"{{"result":"file_patched","outcome":"{outcome}"}}"#),
        );
    }
}

#[test]
fn what_a_newer_worker_says_became_of_a_patch_reads_as_unknown() {
    let reply: ClientResponse = frame::decode(br#"{"result":"file_patched","outcome":"merged_by_hand"}"#).unwrap();

    assert_eq!(reply, ClientResponse::FilePatched(FilePatched::Unknown));
}
