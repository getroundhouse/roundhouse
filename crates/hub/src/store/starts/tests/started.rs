//! A start `store_with_chat`'s chat `s` asked for, of `w-lisbon`, at each step of its making.

use std::path::Path;

use protocol::attachment::{Attachment, MediaType};
use protocol::fixtures::start_follow;
use protocol::model::{
    AgentKind, AskKey, ChatId, FollowEnd, FollowEnded, RunId, SetupStatus, StartedBy, Workspace, WorkspaceId,
    WorkspaceStatus,
};
use protocol::worker::executions::{PromptFailure, WorkerEvent};

use super::super::{PendingStart, StartRecorded};
use crate::store::tests::{new_chat, store_with_chat};
use crate::store::{Judged, Store, WorkspacePlacement};

pub(super) fn lisbon() -> Workspace {
    Workspace {
        name: "lisbon".into(),
        branch: "lisbon".into(),
        status: WorkspaceStatus::Creating,
        setup: SetupStatus::NotStarted,
        started_by: StartedBy::Chat { chat_id: "s".into(), call: Some("toolu_f".into()) },
        ..protocol::fixtures::workspace("w-lisbon")
    }
}

pub(super) fn start() -> PendingStart {
    PendingStart {
        follow_chat: false,
        initial_title: None,
        follow: "f".into(),
        prompt: "Make the build faster".into(),
        files: Vec::new(),
        agent: AgentKind::Claude,
        model: None,
        speed: None,
        origin: None,
        effort: None,
        mode: None,
        chat: None,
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

/// `store_with_chat`'s chat `s` started `w-lisbon`, which is being made.
pub(super) fn started(dir: &Path) -> Store {
    started_with(dir, Vec::new())
}

/// As [`started`], with the prompt carrying [`notes`].
pub(super) fn started_carrying_notes(dir: &Path) -> Store {
    started_with(dir, vec![notes()])
}

fn started_with(dir: &Path, files: Vec<Attachment>) -> Store {
    let store = store_with_chat(dir);
    let recorded = record_carrying(&store, &lisbon(), "toolu_f", files);
    assert!(matches!(recorded, Some(StartRecorded::Started { .. })), "{recorded:?}");
    store
}

pub(super) fn lisbon_id() -> WorkspaceId {
    "w-lisbon".into()
}

pub(super) fn chat() -> ChatId {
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
    let chat = new_chat(chat().as_str(), lisbon_id().as_str());
    store.create_chat(&chat, crate::store::Creation::Seed).unwrap().unwrap();
}

/// Made, with its chat `s-lisbon` kept as the start's, before the prompt is sent.
pub(super) fn with_its_chat(store: &Store) {
    with_a_chat(store);
    store.start_chat_made(&lisbon_id(), &"f".into(), &chat()).unwrap().expect("its start");
}

/// Its prompt is sent to its chat, and nothing more is kept for the start to send.
pub(super) fn with_its_prompt_sent(store: &Store) {
    with_its_chat(store);
    assert!(store.send_start_prompt(&lisbon_id(), &"f".into()).unwrap().0, "its start");
}

/// As its worker has it, without saying whether its agent took it.
pub(super) fn with_its_prompt_on_its_way(store: &Store) {
    with_its_prompt_sent(store);
    store.hands_over("s-lisbon", &start().prompt_id());
}

pub(super) fn takes(store: &Store) -> Judged {
    let taken = WorkerEvent::PromptAccepted { prompt: start().prompt_id(), run: RunId::new(1) };
    store.hears("s-lisbon", taken).told
}

pub(super) fn fails(store: &Store, failure: PromptFailure) -> Judged {
    store.hears("s-lisbon", WorkerEvent::PromptFailed { prompt: start().prompt_id(), failure }).told
}

pub(super) fn archive(store: &Store) -> Judged {
    store.archives("w-lisbon")
}

/// What follows have told the asking chat.
pub(super) fn told(store: &Store) -> Vec<String> {
    store.news_in("s").into_iter().map(|news| news.prompt.text).collect()
}

/// The person stops following the start.
pub(super) fn unfollow(store: &Store) {
    let ended = FollowEnded { at_ms: 5, how: FollowEnd::CalledOffByPerson };
    assert_eq!(store.end_follow(&"s".into(), &"f".into(), ended).unwrap().changed.len(), 1);
}

pub(super) fn how_it_ended(store: &Store) -> Option<FollowEnd> {
    store.follow(&"f".into()).unwrap().ended.map(|ended| ended.how)
}
