use protocol::client::comments::CommentAdd;
use protocol::client::{ClientRequest, ClientResponse, ErrorCode, Outcome};
use protocol::frame;
use protocol::model::{DiffComment, DiffSide};
use protocol::rpc::StreamReply;

use super::{unread_connection, unread_greeting};
use crate::hub::tests::{hub_in, hub_in_again};
use crate::server::dispatch;
use crate::server::hello::Greeting;

fn comment(key: &str, text: &str) -> ClientRequest {
    ClientRequest::CommentAdd(CommentAdd {
        workspace_id: "w".into(),
        path: "example.rs".to_string(),
        side: DiffSide::New,
        line: 1,
        range: None,
        text: text.to_string(),
        client_request_id: Some(key.into()),
    })
}

#[tokio::test]
async fn one_comment_answers_both_streams_and_a_retry_after_the_hub_restarts() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let greeting = || unread_greeting(None);
    let request = || comment("one", "review this");
    let control = unread_connection();
    let independent = unread_connection();

    let (tagged, direct) = tokio::join!(
        dispatch::handle::<ClientResponse>(&hub, &control, greeting(), request()),
        dispatch::handle::<StreamReply>(&hub, &independent, greeting(), request()),
    );
    let ClientResponse::Comment(first) = tagged.unwrap() else { panic!("expected a comment") };
    let bytes = StreamReply::encode(direct).unwrap();
    let same = frame::decode::<Outcome<DiffComment>>(&bytes).unwrap().into_result().unwrap();
    assert_eq!(same, first);
    assert_eq!(hub.comment_list("w".into()).await.unwrap(), std::slice::from_ref(&first));

    let conflict = dispatch::handle::<ClientResponse>(&hub, &control, greeting(), comment("one", "different")).await;
    assert_eq!(conflict.unwrap_err().code, ErrorCode::Conflict);
    drop(hub);

    let restarted = hub_in_again(dir.path());
    let again = dispatch::handle::<ClientResponse>(&restarted, &control, greeting(), request()).await.unwrap();
    assert_eq!(again, ClientResponse::Comment(first));
    dispatch::handle::<ClientResponse>(&restarted, &control, greeting(), comment("two", "review this")).await.unwrap();
    assert_eq!(restarted.comment_list("w".into()).await.unwrap().len(), 2);
}

fn durable(key: &str) -> Greeting {
    unread_greeting(Some(key))
}

#[tokio::test]
async fn durable_add_and_edit_retries_cannot_undo_a_later_edit_or_resurrect_a_deleted_comment() {
    let dir = tempfile::tempdir().unwrap();
    let control = unread_connection();
    let hub = hub_in(dir.path());
    let add = || comment("add", "original");
    let created = dispatch::handle::<ClientResponse>(&hub, &control, durable("add"), add()).await.unwrap();
    let ClientResponse::Comment(first) = created else { panic!("expected a comment") };
    let edit = |text: &str| {
        ClientRequest::CommentEdit(protocol::client::comments::CommentEdit {
            id: first.id.clone(),
            text: text.to_string(),
        })
    };
    dispatch::handle::<ClientResponse>(&hub, &control, durable("a"), edit("before")).await.unwrap();
    dispatch::handle::<ClientResponse>(&hub, &control, durable("b"), edit("after")).await.unwrap();
    drop(hub);

    let hub = hub_in_again(dir.path());
    let conflict = dispatch::handle::<ClientResponse>(&hub, &control, durable("a"), edit("other")).await;
    assert_eq!(conflict.unwrap_err().code, ErrorCode::Conflict);
    let again = dispatch::handle::<StreamReply>(&hub, &control, durable("a"), edit("before")).await;
    let bytes = StreamReply::encode(again).unwrap();
    let current = frame::decode::<Outcome<DiffComment>>(&bytes).unwrap().into_result().unwrap();
    assert_eq!(current.text, "after");
    assert_eq!(hub.comment_list("w".into()).await.unwrap(), [current]);
    let delete = ClientRequest::CommentDelete(protocol::client::comments::CommentDelete { id: first.id });
    dispatch::handle::<ClientResponse>(&hub, &control, durable("delete"), delete).await.unwrap();
    drop(hub);

    let hub = hub_in_again(dir.path());
    let retry = dispatch::handle::<ClientResponse>(&hub, &control, durable("add"), add()).await;
    assert_eq!(retry.unwrap_err().code, ErrorCode::NotFound);
    assert!(hub.comment_list("w".into()).await.unwrap().is_empty());
}

#[tokio::test]
async fn durable_calls_require_a_matching_key_and_rejections_leave_it_available() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let link = unread_connection();
    let send = |request| dispatch::handle::<ClientResponse>(&hub, &link, durable("one"), request);
    let compact = protocol::client::agent::SessionCompact { id: "s".into(), client_msg_id: None, keeping: None };
    assert_eq!(send(ClientRequest::SessionCompact(compact)).await.unwrap_err().code, ErrorCode::InvalidRequest);
    assert_eq!(send(comment("two", "valid")).await.unwrap_err().code, ErrorCode::InvalidRequest);
    assert_eq!(send(comment("one", "")).await.unwrap_err().code, ErrorCode::InvalidRequest);
    assert!(send(comment("one", "valid")).await.is_ok());
    assert_eq!(hub.comment_list("w".into()).await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_durable_retry_of_an_older_clients_comment_cannot_recreate_it_after_deletion() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let link = unread_connection();
    let add = |greeting| dispatch::handle::<ClientResponse>(&hub, &link, greeting, comment("add", "before"));
    let created = add(unread_greeting(None)).await.unwrap();
    assert_eq!(add(durable("add")).await.unwrap(), created);
    let ClientResponse::Comment(first) = created else { panic!("expected a comment") };
    let delete = ClientRequest::CommentDelete(protocol::client::comments::CommentDelete { id: first.id });
    dispatch::handle::<ClientResponse>(&hub, &link, durable("delete"), delete).await.unwrap();
    assert_eq!(add(durable("add")).await.unwrap_err().code, ErrorCode::NotFound);
    assert!(hub.comment_list("w".into()).await.unwrap().is_empty());
}

#[tokio::test]
async fn an_idle_chats_mode_change_is_recorded_with_its_receipt() {
    use protocol::capability::settings::{Effort, Settings};
    use protocol::client::sessions::SessionConfigure;
    use protocol::fixtures::{full_access, plan_mode};

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let link = unread_connection();
    let set = |key: &str, mode| {
        let settings = Settings { mode: Some(mode), effort: Some(Effort::High), ..Settings::default() };
        let request = ClientRequest::SessionConfigure(SessionConfigure { id: "s".into(), settings });
        dispatch::handle::<ClientResponse>(&hub, &link, durable(key), request)
    };
    set("a", plan_mode()).await.unwrap();
    let latest = set("b", full_access()).await.unwrap();
    assert_eq!(set("a", plan_mode()).await.unwrap(), latest);
}

#[tokio::test]
async fn a_retried_question_answer_cannot_put_a_removed_reply_back_after_restart() {
    use protocol::capability::asking::QuestionAnswer;
    use protocol::client::drafts::{ChatQuestionAnswers, ChatQuestionDraft};
    use protocol::event::EventBody;
    use protocol::model::ChatQuestion;

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let link = unread_connection();
    let id = "s".into();
    let question = ChatQuestion { question: protocol::fixtures::question("Where?", &[], false), context: None };
    let ask =
        EventBody::QuestionAsked { question_id: "q".into(), questions: vec![question], reply: None, withdrawn: None };
    hub.store().append(&id, None, &ask, None, None, None).unwrap();
    hub.store().hold_queue(&id).unwrap();
    let change = |text: &str| ChatQuestionAnswers {
        id: id.clone(),
        question_id: "q".into(),
        answers: vec![QuestionAnswer { typed: Some(text.into()), picked: vec![] }],
    };
    let draft =
        |text: &str| ClientRequest::ChatQuestionDraft(ChatQuestionDraft { change: change(text), typed_at_ms: 42 });
    let send = || ClientRequest::ChatQuestionAnswer(change("Release"));
    dispatch::handle::<ClientResponse>(&hub, &link, durable("draft"), draft("Main")).await.unwrap();
    let latest = dispatch::handle::<ClientResponse>(&hub, &link, durable("edit"), draft("Release")).await.unwrap();
    assert_eq!(dispatch::handle::<ClientResponse>(&hub, &link, durable("draft"), draft("Main")).await.unwrap(), latest);
    dispatch::handle::<ClientResponse>(&hub, &link, durable("send"), send()).await.unwrap();
    let queued = hub.store().first_queued(&id).unwrap().unwrap();
    hub.store().unqueue_prompt(&id, &queued.client_msg_id).unwrap();
    drop(hub);

    let hub = hub_in_again(dir.path());
    let repeated = dispatch::handle::<ClientResponse>(&hub, &link, durable("send"), send()).await.unwrap();
    assert_eq!(repeated, ClientResponse::Ok);
    assert!(hub.store().queue(&id).unwrap().is_empty());
    assert!(hub.store().open_question(&id, &"q".into()).unwrap().draft.is_empty());
}

#[tokio::test]
async fn a_recorded_prompt_keeps_its_identity_while_delivery_is_full() {
    use protocol::client::agent::{PromptSent, SessionSend};
    use protocol::prompt::Prompt;
    use protocol::worker::WorkerRequest;

    use crate::hub::tests::{hub_with_worktree, serving, taken};
    use crate::worker_link::{Answer, WorkerLink};

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    let (_release, launch) = tokio::sync::oneshot::channel();
    let held = parking_lot::Mutex::new(Some(launch));
    let worker = WorkerLink::answering_in_time(move |request| {
        if matches!(request, WorkerRequest::AgentStart(_)) {
            return Some(Answer::Later(held.lock().take().unwrap()));
        }
        Some(Answer::Now(Ok(taken(&request))))
    });
    serving(&hub, &worker);
    let connection = unread_connection();
    let send = |key: &str, receipt: bool| {
        let message = SessionSend { id: "s".into(), client_msg_id: key.into(), prompt: Prompt::new(key) };
        let greeting = unread_greeting(receipt.then_some(key));
        dispatch::handle::<ClientResponse>(&hub, &connection, greeting, ClientRequest::SessionSend(message))
    };
    let first = send("saved", true).await.unwrap();
    let second = send("legacy", false).await.unwrap();
    for n in 2..64 {
        send(&n.to_string(), false).await.unwrap();
    }
    assert_eq!(send("excess", false).await.unwrap_err().code, ErrorCode::Conflict);
    for (key, receipt, sent) in [("saved", true, first), ("legacy", false, second)] {
        let ClientResponse::PromptSent(PromptSent::Recorded { seq, duplicate: false }) = sent else { panic!() };
        let retry = send(key, receipt).await.unwrap_or_else(|e| panic!("{key} retry failed: {e:?}"));
        assert_eq!(retry, ClientResponse::PromptSent(PromptSent::Recorded { seq, duplicate: true }));
    }
}
