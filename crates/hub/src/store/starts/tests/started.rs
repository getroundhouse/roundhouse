//! A start `store_with_session`'s chat `s` asked for, of `w-lisbon`, at each step of its making.

use std::path::Path;

use protocol::attachment::{Attachment, MediaType};
use protocol::fixtures::start_follow;
use protocol::model::{
    AgentKind, AskKey, FollowEnd, SessionId, SetupStatus, StartedBy, Workspace, WorkspaceId, WorkspaceStatus,
};

use super::super::{PendingStart, StartRecorded};
use crate::store::tests::{idle_session, store_with_session};
use crate::store::{Ended, Judged, Move, Store, WorkspacePlacement};

pub(super) fn lisbon() -> Workspace {
    Workspace {
        name: "lisbon".into(),
        branch: "lisbon".into(),
        status: WorkspaceStatus::Creating,
        setup: SetupStatus::NotStarted,
        started_by: StartedBy::Session { session_id: "s".into(), call: Some("toolu_f".into()) },
        ..protocol::fixtures::workspace("w-lisbon")
    }
}

pub(super) fn start() -> PendingStart {
    PendingStart {
        follow_chat: false,
        follow: "f".into(),
        prompt: "Make the build faster".into(),
        files: Vec::new(),
        agent: AgentKind::Claude,
        model: None,
        speed: None,
        origin: None,
        effort: None,
        mode: None,
        session: None,
    }
}

pub(super) fn key(call: &str) -> AskKey {
    call.into()
}

/// The file `notes.txt`, which [`started_carrying_notes`] carries.
pub(super) fn notes() -> Attachment {
    Attachment { id: "a-notes".into(), name: "notes.txt".into(), media_type: MediaType::Text, size_bytes: 5 }
}

pub(super) fn record(store: &Store, workspace: &Workspace, call: &str) -> Option<StartRecorded> {
    record_carrying(store, workspace, call, Vec::new())
}

fn record_carrying(store: &Store, workspace: &Workspace, call: &str, files: Vec<Attachment>) -> Option<StartRecorded> {
    let follow = protocol::model::Follow { call: Some(call.into()), ..start_follow("f", workspace.id.as_str()) };
    let placement = WorkspacePlacement::local_checkout("/repo");
    let start = PendingStart { files, ..start() };
    store.record_start(workspace, &placement, &start, &follow, &key(call)).unwrap()
}

/// `store_with_session`'s chat `s` started `w-lisbon`, which is being made.
pub(super) fn started(dir: &Path) -> Store {
    started_with(dir, Vec::new())
}

/// As [`started`], with the prompt carrying [`notes`].
pub(super) fn started_carrying_notes(dir: &Path) -> Store {
    started_with(dir, vec![notes()])
}

fn started_with(dir: &Path, files: Vec<Attachment>) -> Store {
    let store = store_with_session(dir);
    let recorded = record_carrying(&store, &lisbon(), "toolu_f", files);
    assert!(matches!(recorded, Some(StartRecorded::Started { .. })), "{recorded:?}");
    store
}

pub(super) fn lisbon_id() -> WorkspaceId {
    "w-lisbon".into()
}

pub(super) fn chat() -> SessionId {
    "s-lisbon".into()
}

pub(super) fn pending(store: &Store) -> Option<PendingStart> {
    store.pending_start(&lisbon_id()).unwrap()
}

/// Made, before its chat is recorded.
pub(super) fn made(store: &Store) {
    store.workspace_ready(&lisbon_id(), "/w-lisbon", &"lisbon".into(), "main").unwrap();
}

/// Made, with its chat `s-lisbon`, before it's kept as the start's.
pub(super) fn with_a_chat(store: &Store) {
    made(store);
    let mut chat = idle_session(1);
    (chat.session.id, chat.session.workspace_id) = (self::chat(), lisbon_id());
    store.insert_session(&chat, None).unwrap();
}

/// Made, with its chat `s-lisbon` kept as the start's, before the prompt is queued.
pub(super) fn with_its_chat(store: &Store) {
    with_a_chat(store);
    store.start_chat_made(&lisbon_id(), &"f".into(), &chat()).unwrap().expect("its start");
}

/// Its setup ended, so the prompt is queued in its chat, and nothing more is kept for the start to send.
pub(super) fn with_its_prompt_queued(store: &Store) {
    with_its_chat(store);
    store.queue_start_prompt(&lisbon_id(), &"f".into()).unwrap().expect("its start");
}

/// Archives it, or with [`Ended::PutBack`], puts it back as it was, with what that told.
pub(super) fn archive(store: &Store, ended: Ended) -> Judged {
    store.start_move(&lisbon_id(), Move::Archive).unwrap().expect("it was ready");
    store.end_move(&lisbon_id(), Move::Archive, ended).unwrap().1
}

/// What the asking chat's queue has been told.
pub(super) fn told(store: &Store) -> Vec<String> {
    let queue = store.queue(&"s".into()).unwrap();
    queue.into_iter().filter(|queued| !queued.from.is_person()).map(|queued| queued.prompt.text).collect()
}

pub(super) fn how_it_ended(store: &Store) -> Option<FollowEnd> {
    store.follow(&"f".into()).unwrap().ended.map(|ended| ended.how)
}
