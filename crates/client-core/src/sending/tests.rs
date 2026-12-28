use protocol::attachment::{Attachment, MediaType};
use protocol::client::attachments::AttachmentAdd;
use protocol::client::chat_view::{ChatStatus, ChatView, PromptRefusal, PromptView, Saved, Timing};
use protocol::client::v7::ClientToHub;
use protocol::client::{ApiError, ClientRequest, ClientResponse, ErrorCode, ReplyOutcome};
use protocol::model::{AskingToCompact, AttachmentId, ClientMessageId, QueuedPrompt, SessionId};
use protocol::prompt::Prompt;

use super::*;
use crate::client::queries::{Peer, Query};
use crate::stand_in_hub::{Does, StandIn};
use crate::{ChatError, Hub, View};

type Submission = (SessionId, ClientMessageId, Prompt<AttachmentId>, Timing);

/// Does as `adds` says with each file, and hands over each prompt for the test to answer.
fn hub(mut adds: impl FnMut(AttachmentAdd) -> Does + Send + 'static) -> (Connection, flume::Receiver<Query>) {
    let (client, _) =
        StandIn::default()
            .dialed_as("phone")
            .connect_pipe("test", move |request| {
                if let ClientRequest::AttachmentAdd(add) = request { adds(add) } else { Does::Nothing }
            })
            .unwrap();
    let (send, submitted) = flume::unbounded();
    client.use_client_seven(ClientToHub::client(Peer(send)), |_| panic!("unexpected read")).unwrap();
    (client, submitted)
}

fn takes(add: AttachmentAdd) -> Does {
    let AttachmentAdd { id, name, media_type, data, .. } = add;
    let size_bytes = data.into_vec().len() as u64;
    let added = ClientResponse::Attachment(Attachment { id, name, media_type, size_bytes });
    Does::Answers(Box::new(ReplyOutcome::Response(added)))
}

fn next(submitted: &flume::Receiver<Query>) -> (Submission, Query) {
    let query = submitted.recv_timeout(waiting::LIMIT).unwrap();
    assert_eq!(query.request.method.name, "ChatViews.submit");
    (rrpc::decode(&query.request.input).unwrap(), query)
}

type Taken = Result<Saved, PromptRefusal>;

const SENT: Saved = Saved::Sent { logged: Seq::FIRST };

fn log() -> FileToSend {
    FileToSend::checked("build.log", MediaType::Text, b"error at line 42".to_vec()).unwrap()
}

fn on_its_way_in(open: &OpenSession) -> Vec<QueuedPrompt> {
    open.read(|log| log.pending().to_vec())
}

#[test]
fn a_prompt_the_hub_never_answers_comes_back_with_its_files() {
    let (client, submitted) = hub(takes);
    let log = log();
    let queueing = client.start_queueing(&"s".into(), Written::new(Prompt::carrying("why?", vec![log.clone()])));
    next(&submitted).1.respond.send(Err(rrpc::Error::Disconnected)).unwrap();

    let Err(NotTaken { error: ChatError::Failed(error), prompt }) = queueing.wait() else { panic!("the hub took it") };

    assert!(error.no_response(), "{error:?}");
    assert_eq!(prompt.text, "why?");
    assert_eq!(
        prompt.files.iter().map(|file| (&file.attachment, &file.data)).collect::<Vec<_>>(),
        [(&log.attachment, &log.data)]
    );
    assert!(client.queueing(&"s".into(), None).is_empty(), "it's handed back, not shown as queued");
}

#[test]
fn a_prompt_being_queued_shows_until_the_hub_answers_and_not_again_once_the_view_has_it() {
    let (client, submitted) = hub(takes);
    let (chat, written) = (SessionId::from("s"), Written::new(Prompt::new("next")));
    let shown = written.on_its_way();

    let queueing = client.start_queueing(&chat, written);

    assert_eq!(client.queueing(&chat, None), std::slice::from_ref(&shown));
    assert!(client.queueing(&"t".into(), None).is_empty(), "only in its own chat");
    let view = ChatView {
        status: ChatStatus::Working,
        stale: false,
        prompts: vec![PromptView::Queued(shown)],
        unconfirmed: Vec::new(),
        waiting: None,
        suspended: None,
        tasks: Vec::new(),
        agent: protocol::model::AgentKind::Codex,
        steering: None,
        switch_refused: None,
        compacting: AskingToCompact::NothingToCompact,
    };
    assert!(client.queueing(&chat, Some(&view)).is_empty(), "the view shows it");
    next(&submitted).1.answers(Taken::Ok(Saved::Queued));
    assert_eq!(queueing.wait().unwrap(), Saved::Queued);
    assert!(client.queueing(&chat, None).is_empty(), "the hub has answered for it");
}

#[test]
fn a_prompt_being_sent_shows_in_its_chat_until_the_hub_refuses_or_queues_it_or_its_event_comes() {
    let (client, submitted) = hub(takes);
    let open = Hub::caught_up_on(&client).open_transcript(&protocol::fixtures::session("s"), View::Own);
    let send = |reply: Result<Saved, PromptRefusal>| {
        let written = Written::new(Prompt::new("next"));
        let shown = written.on_its_way();
        let sending = open.start_sending(written);
        assert_eq!(on_its_way_in(&open), std::slice::from_ref(&shown));
        next(&submitted).1.answers(reply.clone());
        let answered = sending.wait();
        assert_eq!(answered.is_ok(), reply.is_ok());
        shown
    };

    send(Err(PromptRefusal::Stopping));
    assert!(on_its_way_in(&open).is_empty(), "handed back");
    send(Ok(Saved::Queued));
    assert!(on_its_way_in(&open).is_empty(), "the queue shows it, as it does a typed /compact");
    let shown = send(Ok(SENT));
    assert_eq!(on_its_way_in(&open), [shown], "its event takes it out, which this hub never sends");
}

#[test]
fn a_refused_prompt_stops_showing_though_nothing_waits_to_hear() {
    let (client, submitted) = hub(takes);
    let open = Hub::caught_up_on(&client).open_transcript(&protocol::fixtures::session("s"), View::Own);

    drop(open.start_sending(Written::new(Prompt::new("next"))));

    assert_eq!(on_its_way_in(&open).len(), 1);
    next(&submitted).1.answers(Err::<Saved, _>(PromptRefusal::Stopping));
    client.commands().finished().recv().unwrap();
    assert!(on_its_way_in(&open).is_empty());
}

#[test]
fn a_prompt_says_its_choice_and_whether_it_goes_now_or_later() {
    let (client, submitted) = hub(takes);
    let chat = protocol::fixtures::session("s");
    let choice = chat.composer_selection();
    let open = Hub::caught_up_on(&client).open_transcript(&chat, View::Own);
    let written = || Written::new(Prompt::new("why?").with_selection(choice.clone()));

    let (now, later) = (open.start_sending(written()), client.start_queueing(&chat.id, written()));
    for (timing, reply) in [(Timing::Now, SENT), (Timing::Later, Saved::Queued)] {
        let ((session, _, prompt, asked), query) = next(&submitted);
        assert_eq!((session, asked), (chat.id.clone(), timing));
        assert_eq!(prompt.selection.as_deref(), Some(&choice));
        query.answers(Taken::Ok(reply));
    }

    assert_eq!((now.wait().unwrap(), later.wait().unwrap()), (SENT, Saved::Queued));
}

#[test]
fn a_prompt_on_its_way_is_the_one_written_with_the_hub_s_record_of_each_file() {
    let log = log();
    let written = Written::new(Prompt::carrying("why?", vec![log.clone()]));

    let shown = written.on_its_way();

    assert_eq!(shown.client_msg_id, written.client_msg_id);
    assert_eq!(shown.prompt, Prompt::carrying("why?", vec![log.attachment]));
    assert_ne!(Written::new(Prompt::new("why?")).client_msg_id, written.client_msg_id, "each has its own ID");
}

#[test]
fn a_file_of_a_kind_the_hub_doesnt_know_goes_with_the_prompt_as_one_that_goes_as_it_is() {
    let (said, heard) = flume::unbounded();
    let (client, submitted) = hub(move |add| {
        let _ = said.send(add.media_type);
        if add.media_type == MediaType::Other {
            return takes(add);
        }
        Does::Answers(Box::new(ReplyOutcome::Error(ApiError::new(ErrorCode::Unsupported, "no kind"))))
    });

    let queueing = client.start_queueing(&"s".into(), Written::new(Prompt::carrying("why?", vec![log()])));
    next(&submitted).1.answers(Taken::Ok(Saved::Queued));

    assert_eq!(queueing.wait().unwrap(), Saved::Queued);
    assert_eq!(heard.try_iter().collect::<Vec<_>>(), [MediaType::Text, MediaType::Other]);
}

/// The hub refuses before it saves anything, so the same prompt goes again rather than a second one.
#[test]
fn a_file_the_hub_was_given_goes_again_only_if_the_hub_turns_out_not_to_have_it() {
    let (said, added) = flume::unbounded();
    let (client, submitted) = hub(move |add| {
        let _ = said.send(add.id.clone());
        takes(add)
    });
    let (chat, log) = (SessionId::from("s"), log());
    let file = log.attachment.clone();
    client.attachment_add(&chat, &file.id, &file.name, file.media_type, log.data.clone()).unwrap();
    let queue = |replies: Vec<Result<Saved, PromptRefusal>>| {
        added.drain();
        let queueing = client.start_queueing(&chat, Written::new(Prompt::carrying("why?", vec![log.clone()])));
        let ids: Vec<_> = replies
            .into_iter()
            .map(|reply| {
                let ((_, id, ..), query) = next(&submitted);
                query.answers(reply);
                id
            })
            .collect();
        (queueing.wait().is_ok(), added.drain().count(), ids)
    };

    let (taken, sent_again, _) = queue(vec![Ok(Saved::Queued)]);
    assert_eq!((taken, sent_again), (true, 0), "it was given already");
    let (taken, sent_again, ids) = queue(vec![Err(PromptRefusal::MissingFile), Ok(Saved::Queued)]);
    assert_eq!((taken, sent_again), (true, 1));
    assert_eq!(ids[0], ids[1]);
    let (taken, sent_again, _) = queue(vec![Err(PromptRefusal::Missing)]);
    assert_eq!((taken, sent_again), (false, 0), "the chat is gone, not the file");
}

/// The second waits its turn behind the first, though the first is still adding its file and the second has none.
#[test]
fn prompts_reach_the_hub_in_the_order_they_were_written_though_the_first_is_still_adding_its_file() {
    let (add, adding) = flume::bounded::<()>(1);
    let (client, submitted) = hub(move |file| Does::After(adding.clone(), Box::new(takes(file))));
    let written = |id: &str, files| Written { client_msg_id: id.into(), prompt: Prompt::carrying(id, files) };

    let first = client.start_queueing(&"s".into(), written("q1", vec![log()]));
    let second = client.start_queueing(&"s".into(), written("q2", Vec::new()));
    waiting::thread::wait("second prompt to wait behind first in line", || {
        client.line_waiters(&"s".into()) == 1 || !submitted.is_empty()
    });
    assert!(submitted.is_empty(), "queued while the first was still adding its file");
    add.send(()).unwrap();

    for id in ["q1", "q2"] {
        let ((_, queued, ..), query) = next(&submitted);
        assert_eq!(queued.as_str(), id);
        query.answers(Taken::Ok(Saved::Queued));
    }
    assert_eq!([first, second].map(|queueing| queueing.wait().unwrap()), [Saved::Queued; 2]);
}
