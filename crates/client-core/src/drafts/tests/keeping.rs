use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use protocol::attachment::{Attachment, MediaType};
use protocol::client::chats::ChatRefusal;
use protocol::client::v7::ClientToHub;
use protocol::client::{
    ApiError, ClientRequest, ClientResponse, ErrorCode, ReplyOutcome, attachments, chat_drafts, drafts,
};
use protocol::model::{ClientRequestId, CommentDraft, DecisionDraft, NewWorkspaceDraft, SoFar, Workspace};

use super::super::*;
use crate::client::queries::{Answering, schedule};
use crate::stand_in_hub;
use crate::stand_in_hub::Does;

#[derive(Clone, Copy)]
pub(super) enum Answer {
    /// Takes each file, and says the chat isn't there for the rest, which the keeper takes as an answer like any other.
    Answered,
    /// Answers as `Answered` does, but refuses any file but `Other`, as a hub older than the app does, and says
    /// `refused` first.
    KnowsNoKindOfFile,
    HangsUp,
    /// Answers as `Answered` does, but refuses every chat's draft with `Conflict`, as for one typed later elsewhere.
    TypedLaterElsewhere,
}

/// What the stand-in hub heard, by chat, workspace or `dialog`: each draft's text then the files it names, or `+` or
/// `-` and a file's ID for one added or let go of. A decision or a comment starts with which it is.
type Heard = flume::Receiver<(String, String)>;

pub(super) fn hub(socket: &Path, answer: Answer) -> (Connection, Heard) {
    let (said, heard) = flume::unbounded();
    let rpc = said.clone();
    stand_in_hub::listen(socket, move |request| {
        let added = added(&request);
        let Some((id, what)) = heard_of(request) else { return Does::Nothing };
        let code = match answer {
            Answer::KnowsNoKindOfFile if added.as_ref().is_some_and(|file| file.media_type != MediaType::Other) => {
                ErrorCode::Unsupported
            }
            Answer::Answered | Answer::KnowsNoKindOfFile | Answer::TypedLaterElsewhere => ErrorCode::NotFound,
            Answer::HangsUp => return Does::HangsUp,
        };
        let refused = code == ErrorCode::Unsupported;
        let _ = said.send((id, if refused { format!("refused {what}") } else { what }));
        let outcome = match added {
            Some(file) if code == ErrorCode::NotFound => ReplyOutcome::Response(ClientResponse::Attachment(file)),
            _ => ReplyOutcome::Error(ApiError::new(code, "a fake hub")),
        };
        Does::Answers(Box::new(outcome))
    });
    let client = stand_in_hub::connect_as(socket, "writer", "test").unwrap();
    attach(&client, move |request| {
        let code = match answer {
            Answer::HangsUp => return Err(rrpc::Error::Disconnected),
            Answer::TypedLaterElsewhere => ChatRefusal::Conflict("typed later".into()),
            Answer::Answered | Answer::KnowsNoKindOfFile => ChatRefusal::Missing("gone".into()),
        };
        let came = match request.method.name {
            "ChatDrafts.save_composer" => {
                let (id, _, draft, _): Composer = rrpc::decode(&request.input)?;
                let named = draft.files.iter().map(|file| format!(" {file}"));
                (id.to_string(), named.fold(draft.text, |text, file| text + &file))
            }
            "ChatDrafts.save_decision" => {
                let (id, _, _, draft): Decision = rrpc::decode(&request.input)?;
                let words = draft.and_then(|draft| match draft.so_far {
                    SoFar::Use { words, .. } => Some(words),
                    SoFar::Answers { .. } | SoFar::Unknown => None,
                });
                (id.to_string(), format!("decision {}", words.as_deref().unwrap_or("none")))
            }
            other => panic!("unexpected command {other}"),
        };
        let _ = rpc.send(came);
        rrpc::encode(Err::<(), _>(code))
    });
    (client, heard)
}

pub(super) type Composer = (ChatId, ClientRequestId, DraftToKeep, i64);
type Decision = (ChatId, ClientRequestId, protocol::model::ApprovalId, Option<DecisionDraft>);

pub(super) fn attach(
    client: &Connection,
    answer: impl Fn(rrpc::Request) -> rrpc::Result<Vec<u8>> + Send + Sync + 'static,
) {
    client.use_client_seven(ClientToHub::client(Answering(answer)), schedule).unwrap();
}

fn added(request: &ClientRequest) -> Option<Attachment> {
    let (ClientRequest::AttachmentAdd(attachments::AttachmentAdd { id, name, media_type, data, .. })
    | ClientRequest::NewWorkspaceDraftFileAdd(drafts::NewWorkspaceDraftFileAdd { id, name, media_type, data })) =
        request
    else {
        return None;
    };
    let size_bytes = data.as_slice().len() as u64;
    Some(Attachment { id: id.clone(), name: name.clone(), media_type: *media_type, size_bytes })
}

/// What a fake hub says it heard of a request, for one the keeper makes.
fn heard_of(request: ClientRequest) -> Option<(String, String)> {
    if let ClientRequest::AttachmentAdd(attachments::AttachmentAdd { chat_id, id, .. }) = request {
        return Some((chat_id.to_string(), format!("+{id}")));
    }
    if let ClientRequest::AttachmentRemove(attachments::AttachmentRemove { chat_id, id }) = request {
        return Some((chat_id.to_string(), format!("-{id}")));
    }
    if let ClientRequest::WorkspaceCommentDraft(drafts::WorkspaceCommentDraft { id, draft }) = request {
        let text = draft.map(|draft| draft.text);
        return Some((id.to_string(), format!("comment {}", text.as_deref().unwrap_or("none"))));
    }
    let dialog = || "dialog".to_string();
    if let ClientRequest::NewWorkspaceDraftKeep(drafts::NewWorkspaceDraftKeep { draft }) = request {
        let named = draft.files.iter().map(|file| format!(" {file}"));
        return Some((dialog(), named.fold(draft.text, |text, file| text + &file)));
    }
    if let ClientRequest::NewWorkspaceDraftFileAdd(drafts::NewWorkspaceDraftFileAdd { id, .. }) = request {
        return Some((dialog(), format!("+{id}")));
    }
    if let ClientRequest::NewWorkspaceDraftFileRemove(drafts::NewWorkspaceDraftFileRemove { id }) = request {
        return Some((dialog(), format!("-{id}")));
    }
    None
}

pub(super) fn chat(id: &str) -> ChatId {
    id.into()
}

pub(super) fn file(id: &str) -> FileToSend {
    let mut file = FileToSend::checked("notes.txt", protocol::attachment::MediaType::Text, b"a line".to_vec()).unwrap();
    file.attachment.id = id.into();
    file
}

pub(super) fn kept(drafts: &Drafts, heard: &Heard) -> Vec<(String, String)> {
    drafts.flushed().recv_timeout(waiting::LIMIT).unwrap();
    heard.try_iter().collect()
}

pub(super) fn pairs(said: &[(&str, &str)]) -> Vec<(String, String)> {
    said.iter().map(|(id, text)| ((*id).to_string(), (*text).to_string())).collect()
}

#[test]
fn only_the_newest_of_each_chat_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let (client, heard) = hub(&dir.path().join("hub.sock"), Answer::Answered);
    let drafts = Drafts::start(&client);

    for text in ["h", "he", "hel", "hello"] {
        drafts.typed(DraftChange::Composer(chat("a"), DraftToKeep::new(text)));
    }
    drafts.typed(DraftChange::Composer(chat("b"), DraftToKeep::new("other")));

    let mut later = kept(&drafts, &heard);
    later.sort();
    assert_eq!(later, pairs(&[("a", "hello"), ("b", "other")]), "a word typed isn't a call for each letter");
}

#[test]
fn typing_that_goes_on_is_still_kept_every_so_often() {
    let dir = tempfile::tempdir().unwrap();
    let (client, heard) = hub(&dir.path().join("hub.sock"), Answer::Answered);
    let drafts = Drafts::start(&client);
    let (stop, stopped) = flume::bounded::<()>(1);
    // A letter at a time, more often than the pause, until told to stop. Each change would put off a keeper that waits
    // for typing to stop, so it would never hear one.
    let typing = std::thread::spawn({
        let drafts = drafts.clone();
        move || {
            let mut text = String::new();
            while stopped.recv_timeout(PAUSE / 10).is_err() {
                text.push('a');
                drafts.typed(DraftChange::Composer(chat("a"), DraftToKeep::new(text.clone())));
            }
        }
    });

    let during = heard.recv_timeout(waiting::LIMIT);

    stop.send(()).unwrap();
    typing.join().unwrap();
    assert!(during.unwrap().1.starts_with('a'), "something was kept while typing went on");
}

#[test]
fn a_change_kept_at_once_takes_the_place_of_one_still_waiting() {
    let dir = tempfile::tempdir().unwrap();
    let (client, heard) = hub(&dir.path().join("hub.sock"), Answer::Answered);
    let drafts = Drafts::start(&client);

    drafts.typed(DraftChange::Composer(chat("a"), DraftToKeep::new("sent, and more")));
    drafts.set(DraftChange::Composer(chat("a"), DraftToKeep::default()));

    assert_eq!(heard.recv_timeout(waiting::LIMIT).unwrap(), ("a".to_string(), String::new()));
    assert_eq!(kept(&drafts, &heard), [], "what it replaced is never kept, so it can't outlive it");
}

#[test]
fn what_hasnt_reached_the_hub_is_counted_until_it_has() {
    let dir = tempfile::tempdir().unwrap();
    let (gone, _) = hub(&dir.path().join("gone.sock"), Answer::HangsUp);
    let drafts = Drafts::start(&gone);

    drafts.typed(DraftChange::Composer(chat("a"), DraftToKeep::new("typed as the hub went")));

    assert!(drafts.unkept(&DraftKey::Composer(chat("a"))), "from the moment it's handed over");
    drafts.flushed().recv_timeout(waiting::LIMIT).unwrap();
    assert!(drafts.unkept(&DraftKey::Composer(chat("a"))), "and while there's no hub to take it");
    assert!(!drafts.unkept(&DraftKey::Composer(chat("b"))));
    let (client, heard) = hub(&dir.path().join("hub.sock"), Answer::Answered);
    drafts.reconnect(&client);
    kept(&drafts, &heard);
    assert!(!drafts.unkept(&DraftKey::Composer(chat("a"))));
}

#[test]
fn a_draft_the_connection_couldnt_take_is_kept_on_the_next() {
    let dir = tempfile::tempdir().unwrap();
    let (gone, _) = hub(&dir.path().join("gone.sock"), Answer::HangsUp);
    let drafts = Drafts::start(&gone);
    drafts.typed(DraftChange::Composer(chat("a"), DraftToKeep::new("typed while the hub went")));
    drafts.flushed().recv_timeout(waiting::LIMIT).unwrap();
    let (client, heard) = hub(&dir.path().join("hub.sock"), Answer::Answered);

    drafts.reconnect(&client);

    assert_eq!(kept(&drafts, &heard), pairs(&[("a", "typed while the hub went")]));
}

#[test]
fn flushed_answers_at_once_with_nothing_to_keep() {
    let dir = tempfile::tempdir().unwrap();
    let (client, _) = hub(&dir.path().join("hub.sock"), Answer::Answered);

    let drafts = Drafts::start(&client);

    drafts.flushed().recv_timeout(waiting::LIMIT).unwrap();
}

#[test]
fn a_file_reaches_the_hub_before_the_draft_that_names_it() {
    let dir = tempfile::tempdir().unwrap();
    let (gone, _) = hub(&dir.path().join("gone.sock"), Answer::HangsUp);
    let drafts = Drafts::start(&gone);
    drafts.typed(DraftChange::Composer(chat("a"), DraftToKeep::new("first")));
    drafts.flushed().recv_timeout(waiting::LIMIT).unwrap();
    // Given while the hub was gone, so the next connection has both to keep at once.
    let notes = file("f1");
    drafts.set(DraftChange::Composer(
        chat("a"),
        DraftToKeep { text: "look".to_string(), files: vec![notes.attachment.id.clone()], ..Default::default() },
    ));
    drafts.attach(FilesFor::Chat(chat("a")), notes);
    let (client, heard) = hub(&dir.path().join("hub.sock"), Answer::Answered);

    drafts.reconnect(&client);

    assert_eq!(kept(&drafts, &heard), pairs(&[("a", "+f1"), ("a", "look f1")]), "the hub leaves out one it hasn't got");
}

#[test]
fn a_file_let_go_of_waits_for_the_draft_that_stopped_naming_it() {
    let dir = tempfile::tempdir().unwrap();
    let (client, heard) = hub(&dir.path().join("hub.sock"), Answer::Answered);
    let drafts = Drafts::start(&client);
    drafts.typed(DraftChange::Composer(chat("a"), DraftToKeep::new("h")));
    heard.recv_timeout(waiting::LIMIT).unwrap();
    drafts.typed(DraftChange::Composer(chat("a"), DraftToKeep::new("without it")));

    drafts.detach(FilesFor::Chat(chat("a")), &"f1".into());

    assert_eq!(kept(&drafts, &heard), pairs(&[("a", "without it"), ("a", "-f1")]), "the hub keeps any a draft names");
}

#[test]
fn a_file_this_connection_has_given_the_hub_isnt_added_again() {
    let dir = tempfile::tempdir().unwrap();
    let (client, heard) = hub(&dir.path().join("hub.sock"), Answer::Answered);
    let drafts = Drafts::start(&client);
    drafts.attach(FilesFor::Chat(chat("a")), file("f1"));
    drafts.flushed().recv_timeout(waiting::LIMIT).unwrap();

    // As a composer does with the files of a prompt that comes back because it couldn't be sent.
    drafts.attach(FilesFor::Chat(chat("a")), file("f1"));

    assert_eq!(kept(&drafts, &heard), pairs(&[("a", "+f1")]));
    assert!(!drafts.unkept(&DraftKey::Composer(chat("a"))), "it counts as having reached the hub");
}

/// Answers with the record each draft is kept on, at the next of its revisions from `first`.
pub(super) fn keeping_hub(socket: &Path, first: u64) -> Connection {
    let next = Arc::new(AtomicU64::new(first));
    let rpc = next.clone();
    stand_in_hub::listen(socket, move |request| {
        let next = next.fetch_add(1, Ordering::Relaxed);
        let kept = if let ClientRequest::WorkspaceCommentDraft(drafts::WorkspaceCommentDraft { id, draft }) = request {
            ClientResponse::Workspace(writing(id.as_str(), next, draft))
        } else if let ClientRequest::NewWorkspaceDraftKeep(drafts::NewWorkspaceDraftKeep { draft }) = request {
            ClientResponse::NewWorkspaceDraft(NewWorkspaceDraft {
                rev: Rev::new(next),
                text: draft.text,
                ..Default::default()
            })
        } else {
            return Does::Nothing;
        };
        Does::Answers(Box::new(ReplyOutcome::Response(kept)))
    });
    let client = stand_in_hub::connect_as(socket, "writer", "test").unwrap();
    attach(&client, move |request| {
        let rev = Rev::new(rpc.fetch_add(1, Ordering::Relaxed));
        match request.method.name {
            "ChatDrafts.save_composer" => {
                let (id, _, sent, _): Composer = rrpc::decode(&request.input)?;
                let draft = Draft { text: sent.text, ..Default::default() };
                rrpc::encode(Ok::<_, ChatRefusal>(chat_drafts::KeptDraft { id, rev, draft }))
            }
            "ChatDrafts.save_decision" => {
                let (id, _, approval, draft): Decision = rrpc::decode(&request.input)?;
                rrpc::encode(Ok::<_, ChatRefusal>(chat_drafts::KeptDecision { id, approval, rev, draft, open: true }))
            }
            other => panic!("unexpected command {other}"),
        }
    });
    client
}

pub(super) fn told(id: &str, rev: u64, typed: &str) -> chat_drafts::KeptDraft {
    let draft = Draft { text: typed.to_string(), files: Vec::new(), ..Default::default() };
    chat_drafts::KeptDraft { rev: Rev::new(rev), draft, id: id.into() }
}

pub(super) fn writing(id: &str, rev: u64, comment: Option<CommentDraft>) -> Workspace {
    Workspace { rev: Rev::new(rev), comment_draft: comment, ..protocol::fixtures::workspace(id) }
}
