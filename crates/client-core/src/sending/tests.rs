// Against a stand-in hub on a Unix socket.
#![cfg(unix)]

use std::path::Path;

use protocol::attachment::{Attachment, MediaType};
use protocol::client::{ApiError, ClientRequest, ClientResponse, ErrorCode, ReplyOutcome, agent, attachments, queue};
use protocol::model::QueuedPrompt;
use protocol::prompt::Prompt;

use super::*;
use crate::stand_in_hub::{self, Does};
use crate::{Hub, View};

#[test]
fn a_prompt_the_hub_never_takes_comes_back_with_its_files() {
    let dir = tempfile::tempdir().unwrap();
    let client = stand_in_hub::connect(&dir.path().join("hub.sock"), |_| Does::HangsUp);
    let log = FileToSend::checked("build.log", MediaType::Text, b"error at line 42".to_vec()).unwrap();
    let written = Written::new(Prompt::carrying("why?", vec![log.clone()]));

    let Err(NotTaken { error, prompt }) = client.start_queueing(&"s".into(), written).wait() else {
        panic!("the hub took it")
    };

    assert!(matches!(error, ClientError::Disconnected | ClientError::Io(_)), "{error:?}");
    assert_eq!(prompt.text, "why?");
    assert_eq!(
        prompt.files.iter().map(|file| (&file.attachment, &file.data)).collect::<Vec<_>>(),
        [(&log.attachment, &log.data)]
    );
    assert!(client.queueing(&protocol::fixtures::session("s")).is_empty(), "it's handed back, not shown as queued");
}

#[test]
fn a_prompt_being_queued_shows_until_the_hub_answers_and_not_again_once_it_s_on_the_record() {
    let dir = tempfile::tempdir().unwrap();
    let (answer, answered) = flume::bounded::<()>(0);
    let client = stand_in_hub::connect(&dir.path().join("hub.sock"), move |request| {
        let ClientRequest::SessionQueue(queue::SessionQueue { id, .. }) = request else { return Does::Nothing };
        let _ = answered.recv();
        Does::Answers(Box::new(ReplyOutcome::Response(ClientResponse::Session(protocol::fixtures::session(
            id.as_str(),
        )))))
    });
    let (session, written) = (protocol::fixtures::session("s"), Written::new(Prompt::new("next")));
    let shown = written.on_its_way();

    let queueing = client.start_queueing(&session.id, written);

    assert_eq!(client.queueing(&session), std::slice::from_ref(&shown));
    assert!(client.queueing(&protocol::fixtures::session("t")).is_empty(), "only in its own chat");
    let mut on_record = session.clone();
    on_record.queued.push(shown);
    assert!(client.queueing(&on_record).is_empty(), "the record shows it");
    answer.send(()).unwrap();
    queueing.wait().unwrap();
    assert!(client.queueing(&session).is_empty(), "the hub has answered for it");
}

fn recorded() -> ClientResponse {
    ClientResponse::PromptSent(agent::PromptSent::Recorded { seq: Seq::new(1), duplicate: false })
}

fn on_its_way_in(open: &OpenSession) -> Vec<QueuedPrompt> {
    open.read(|log| log.pending().to_vec())
}

#[test]
fn a_prompt_being_sent_shows_in_its_chat_and_stays_once_the_hub_has_recorded_it() {
    let dir = tempfile::tempdir().unwrap();
    let (answer, answered) = flume::bounded::<()>(0);
    let client = stand_in_hub::connect(&dir.path().join("hub.sock"), move |request| {
        if !matches!(request, ClientRequest::SessionSend(_)) {
            return Does::Nothing;
        }
        let _ = answered.recv();
        Does::Answers(Box::new(ReplyOutcome::Response(recorded())))
    });
    let hub = Hub::caught_up_on(&client);
    let open = hub.open_transcript(&protocol::fixtures::session("s"), View::Own);
    let written = Written::new(Prompt::new("next"));
    let shown = written.on_its_way();

    let sending = open.start_sending(written);

    assert_eq!(on_its_way_in(&open), std::slice::from_ref(&shown));
    answer.send(()).unwrap();
    assert_eq!(sending.wait().unwrap(), agent::PromptSent::Recorded { seq: Seq::new(1), duplicate: false });
    assert_eq!(on_its_way_in(&open), [shown], "its event takes it out, which this hub never sends");
}

#[test]
fn a_prompt_the_hub_refuses_stops_showing_though_nothing_waits_to_hear() {
    let dir = tempfile::tempdir().unwrap();
    let (answer, answered) = flume::bounded::<()>(0);
    let client = stand_in_hub::connect(&dir.path().join("hub.sock"), move |request| {
        if !matches!(request, ClientRequest::SessionSend(_)) {
            return Does::Nothing;
        }
        let _ = answered.recv();
        Does::Answers(Box::new(ReplyOutcome::Error(ApiError::new(ErrorCode::Conflict, "the workspace is archived"))))
    });
    let hub = Hub::caught_up_on(&client);
    let open = hub.open_transcript(&protocol::fixtures::session("s"), View::Own);

    drop(open.start_sending(Written::new(Prompt::new("next"))));

    assert_eq!(on_its_way_in(&open).len(), 1);
    answer.send(()).unwrap();
    client.commands().finished().recv().unwrap();
    assert!(on_its_way_in(&open).is_empty());
}

#[test]
fn a_prompt_the_hub_queues_stops_showing_as_on_its_way_since_the_queue_shows_it() {
    let dir = tempfile::tempdir().unwrap();
    let client = stand_in_hub::connect(&dir.path().join("hub.sock"), |request| {
        let ClientRequest::SessionSend(agent::SessionSend { id, .. }) = request else { return Does::Nothing };
        let session = Box::new(protocol::fixtures::session(id.as_str()));
        Does::Answers(Box::new(ReplyOutcome::Response(ClientResponse::PromptSent(agent::PromptSent::Queued {
            session,
        }))))
    });
    let hub = Hub::caught_up_on(&client);
    let open = hub.open_transcript(&protocol::fixtures::session("s"), View::Own);

    let sent = open.start_sending(Written::new(Prompt::new("/compact"))).wait().unwrap();

    assert!(matches!(sent, agent::PromptSent::Queued { .. }));
    assert!(on_its_way_in(&open).is_empty());
}

#[test]
fn a_selected_prompt_is_never_retried_without_its_choice_on_an_older_hub() {
    let dir = tempfile::tempdir().unwrap();
    let (said, heard) = flume::unbounded();
    let client = stand_in_hub::connect(&dir.path().join("hub.sock"), move |request| {
        if let ClientRequest::SessionSubmit(request) = request {
            let _ = said.send(Some((request.delivery, request.prompt.selection.clone())));
        } else if matches!(
            request,
            ClientRequest::SessionSend(_) | ClientRequest::SessionPrompt(_) | ClientRequest::SessionQueue(_)
        ) {
            let _ = said.send(None);
        } else {
            return Does::Nothing;
        }
        Does::Answers(Box::new(ReplyOutcome::Error(ApiError::new(ErrorCode::Unsupported, "unknown request"))))
    });
    let chat = protocol::fixtures::session("s");
    let choice = chat.composer_selection();
    let written = || Written::new(Prompt::new("why?").with_selection(choice.clone()));
    assert!(client.send_prompt(&chat.id, &written()).is_err());
    assert!(client.start_queueing(&chat.id, written()).wait().is_err());
    let expected = [protocol::model::QueueDelivery::Steer, protocol::model::QueueDelivery::Queue];
    assert_eq!(heard.try_iter().collect::<Vec<_>>(), expected.map(|how| Some((how, Some(Box::new(choice.clone()))))));
}

#[test]
fn a_hub_from_before_session_send_is_sent_the_prompt_as_session_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let (said, heard) = flume::unbounded();
    let client = stand_in_hub::connect(&dir.path().join("hub.sock"), move |request| {
        let outcome = if matches!(request, ClientRequest::SessionSend(_)) {
            let _ = said.send("send");
            ReplyOutcome::Error(ApiError::new(ErrorCode::Unsupported, "unknown request"))
        } else if let ClientRequest::SessionPrompt(agent::SessionPrompt { client_msg_id, .. }) = request {
            let _ = said.send(if client_msg_id.is_some() { "prompt, with its ID" } else { "prompt" });
            ReplyOutcome::Response(ClientResponse::PromptRecorded(agent::PromptRecorded {
                seq: Seq::new(1),
                duplicate: false,
            }))
        } else {
            return Does::Nothing;
        };
        Does::Answers(Box::new(outcome))
    });

    let sent = client.send_prompt(&"s".into(), &Written::new(Prompt::new("why?"))).unwrap();

    assert_eq!(sent, agent::PromptSent::Recorded { seq: Seq::new(1), duplicate: false });
    assert_eq!(heard.try_iter().collect::<Vec<_>>(), ["send", "prompt, with its ID"]);
}

/// Says it hasn't got a file the first `missing` prompts carry.
fn hub_that_says(socket: &Path, mut missing: usize) -> (Connection, flume::Receiver<String>) {
    let (said, heard) = flume::unbounded();
    let client = stand_in_hub::connect(socket, move |request| {
        // Only what these tests send is answered.
        let (prompt, taken) = if matches!(request, ClientRequest::SessionSend(_)) {
            ("prompt", recorded())
        } else if let ClientRequest::SessionQueue(queue::SessionQueue { id, .. }) = &request {
            ("queued", ClientResponse::Session(protocol::fixtures::session(id.as_str())))
        } else if let ClientRequest::AttachmentAdd(attachments::AttachmentAdd { id, name, media_type, data, .. }) =
            request
        {
            let _ = said.send(format!("add {id}"));
            let size_bytes = data.into_vec().len() as u64;
            let added = ClientResponse::Attachment(Attachment { id, name, media_type, size_bytes });
            return Does::Answers(Box::new(ReplyOutcome::Response(added)));
        } else {
            return Does::Nothing;
        };
        if missing > 0 {
            missing -= 1;
            let _ = said.send(format!("{prompt}, not taken"));
            return Does::Answers(Box::new(ReplyOutcome::Error(ApiError::new(ErrorCode::NotFound, "no attachment"))));
        }
        let _ = said.send(prompt.to_string());
        Does::Answers(Box::new(ReplyOutcome::Response(taken)))
    });
    (client, heard)
}

fn log() -> FileToSend {
    FileToSend::checked("build.log", MediaType::Text, b"error at line 42".to_vec()).unwrap()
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
    let dir = tempfile::tempdir().unwrap();
    let (said, heard) = flume::unbounded();
    let client = stand_in_hub::connect(&dir.path().join("hub.sock"), move |request| {
        let outcome = if matches!(request, ClientRequest::SessionSend(_)) {
            let _ = said.send("prompt".to_string());
            ReplyOutcome::Response(recorded())
        } else if let ClientRequest::AttachmentAdd(attachments::AttachmentAdd { id, name, media_type, data, .. }) =
            request
        {
            if media_type != MediaType::Other {
                let _ = said.send(format!("refused {}", media_type.mime()));
                return Does::Answers(Box::new(ReplyOutcome::Error(ApiError::new(ErrorCode::Unsupported, "no kind"))));
            }
            let _ = said.send(format!("add {}", media_type.mime()));
            let size_bytes = data.into_vec().len() as u64;
            ReplyOutcome::Response(ClientResponse::Attachment(Attachment { id, name, media_type, size_bytes }))
        } else {
            return Does::Nothing;
        };
        Does::Answers(Box::new(outcome))
    });

    client.send_prompt(&"s".into(), &Written::new(Prompt::carrying("why?", vec![log()]))).unwrap();

    let said = ["refused text/plain", "add application/octet-stream", "prompt"];
    assert_eq!(heard.try_iter().collect::<Vec<_>>(), said);
}

#[test]
fn a_file_this_connection_gave_the_hub_isnt_sent_again_with_the_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let (client, heard) = hub_that_says(&dir.path().join("hub.sock"), 0);
    let log = log();
    let attachment = &log.attachment;
    client
        .attachment_add(&"s".into(), &attachment.id, &attachment.name, attachment.media_type, log.data.clone())
        .unwrap();

    client.send_prompt(&"s".into(), &Written::new(Prompt::carrying("why?", vec![log.clone()]))).unwrap();

    let id = &log.attachment.id;
    assert_eq!(heard.try_iter().collect::<Vec<_>>(), [format!("add {id}"), "prompt".to_string()]);
}

#[test]
fn a_file_the_hub_turns_out_not_to_have_is_sent_again_and_the_prompt_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let (client, heard) = hub_that_says(&dir.path().join("hub.sock"), 1);
    let log = log();
    let attachment = &log.attachment;
    client
        .attachment_add(&"s".into(), &attachment.id, &attachment.name, attachment.media_type, log.data.clone())
        .unwrap();

    client.send_prompt(&"s".into(), &Written::new(Prompt::carrying("why?", vec![log.clone()]))).unwrap();

    let added = format!("add {}", log.attachment.id);
    let said = [added.clone(), "prompt, not taken".to_string(), added, "prompt".to_string()];
    assert_eq!(heard.try_iter().collect::<Vec<_>>(), said);
}

#[test]
fn a_queued_prompts_file_the_hub_turns_out_not_to_have_is_sent_again_and_the_prompt_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let (client, heard) = hub_that_says(&dir.path().join("hub.sock"), 1);
    let log = log();
    let attachment = &log.attachment;
    client
        .attachment_add(&"s".into(), &attachment.id, &attachment.name, attachment.media_type, log.data.clone())
        .unwrap();

    client.start_queueing(&"s".into(), Written::new(Prompt::carrying("why?", vec![log.clone()]))).wait().unwrap();

    let added = format!("add {}", log.attachment.id);
    let said = [added.clone(), "queued, not taken".to_string(), added, "queued".to_string()];
    assert_eq!(heard.try_iter().collect::<Vec<_>>(), said);
}

/// Each chat's prompts reach the hub in the order they were written, so the second waits its turn behind the first,
/// though the first is still adding its file and the second has none to add.
#[test]
fn prompts_are_queued_in_the_order_they_were_written_though_the_first_is_still_adding_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let (said, heard) = flume::unbounded();
    let (add, adding) = flume::bounded::<()>(1);
    let client = stand_in_hub::connect(&dir.path().join("hub.sock"), move |request| {
        if let ClientRequest::AttachmentAdd(attachments::AttachmentAdd { id, name, media_type, data, .. }) = request {
            let size_bytes = data.into_vec().len() as u64;
            let added = ClientResponse::Attachment(Attachment { id, name, media_type, size_bytes });
            return Does::After(adding.clone(), Box::new(Does::Answers(Box::new(ReplyOutcome::Response(added)))));
        }
        let ClientRequest::SessionQueue(queue::SessionQueue { id, client_msg_id, .. }) = request else {
            return Does::Nothing;
        };
        let _ = said.send(client_msg_id);
        Does::Answers(Box::new(ReplyOutcome::Response(ClientResponse::Session(protocol::fixtures::session(
            id.as_str(),
        )))))
    });
    let written = |id: &str, files| Written { client_msg_id: id.into(), prompt: Prompt::carrying(id, files) };

    let first = client.start_queueing(&"s".into(), written("q1", vec![log()]));
    let second = client.start_queueing(&"s".into(), written("q2", Vec::new()));
    // Long enough for the second to reach the hub, were it not waiting for the first.
    waiting::thread::for_what_mustnt_happen(std::time::Duration::from_millis(200));
    let meanwhile: Vec<_> = heard.try_iter().collect();
    add.send(()).unwrap();
    first.wait().unwrap();
    second.wait().unwrap();

    assert_eq!(meanwhile, [], "queued while the first was still adding its file");
    let queued: Vec<_> = heard.try_iter().map(|id| id.as_str().to_string()).collect();
    assert_eq!(queued, ["q1", "q2"], "in the order they were written");
}
