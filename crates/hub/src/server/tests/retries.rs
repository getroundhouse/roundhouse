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
async fn replaying_either_draft_save_after_restart_returns_the_latest_edit_without_overwriting_it() {
    use protocol::client::chat_drafts::ChatDraftsClient;
    use protocol::model::{DecisionDraft, DraftToKeep, SoFar};
    use tokio::runtime::Handle;

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let first = ChatDraftsClient::new(hub.seven_for_test("first", Handle::current()));
    let next = ChatDraftsClient::new(hub.seven_for_test("next", Handle::current()));
    let id = protocol::model::ChatId::from("s");
    hub.store()
        .append(&id, None, &protocol::fixtures::approval_request("q", protocol::fixtures::to_run("ls")).into())
        .unwrap();
    let decision = || {
        Some(DecisionDraft {
            approval_id: "q".into(),
            so_far: SoFar::Use { chosen: None, words: "once".into(), writing: true },
        })
    };
    let save = |client: &ChatDraftsClient| client.save_composer(id.clone(), "a".into(), DraftToKeep::new("first"), 10);
    let answer = |client: &ChatDraftsClient| client.save_decision(id.clone(), "a".into(), "q".into(), decision());

    save(&first).await.unwrap().unwrap();
    let kept = answer(&first).await.unwrap().unwrap();
    assert_eq!(kept.draft, decision());
    let stale = next.save_composer(id.clone(), "a".into(), DraftToKeep::new("offline"), 9).await.unwrap();
    assert!(matches!(stale, Err(protocol::client::chats::ChatRefusal::Conflict(_))));
    let changed = next.save_composer(id.clone(), "a".into(), DraftToKeep::new("next"), 10).await.unwrap();
    let changed = changed.unwrap();
    let cleared = next.save_decision(id.clone(), "a".into(), "q".into(), None).await.unwrap().unwrap();
    assert!(cleared.rev > changed.rev);
    assert!(cleared.draft.is_none());
    assert!(!hub.has_scheduler(&id));
    drop((first, next, hub));

    let hub = hub_in_again(dir.path());
    let first = ChatDraftsClient::new(hub.seven_for_test("first", Handle::current()));
    let reused = first.save_composer(id.clone(), "a".into(), DraftToKeep::new("other"), 11).await.unwrap();
    assert!(matches!(reused, Err(protocol::client::chats::ChatRefusal::Conflict(_))));
    let current = save(&first).await.unwrap().unwrap();
    assert_eq!(current.draft.text, "next");
    assert_eq!(current.rev, cleared.rev);
    assert_eq!(answer(&first).await.unwrap().unwrap(), cleared);
    assert!(!hub.has_scheduler(&id));
}

#[tokio::test]
async fn a_retried_question_answer_cannot_put_a_removed_reply_back_after_restart() {
    use protocol::capability::asking::QuestionAnswer;
    use protocol::client::drafts::{ChatQuestionAnswers, ChatQuestionDraft};
    use protocol::event::EventBody;
    use protocol::model::{ChatQuestion, StoppedBy};

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let link = unread_connection();
    let id = "s".into();
    let question = ChatQuestion { question: protocol::fixtures::question("Where?", &[], false), context: None };
    let ask =
        EventBody::QuestionAsked { question_id: "q".into(), questions: vec![question], reply: None, withdrawn: None };
    hub.store().append(&id, None, &ask).unwrap();
    hub.scheduler(&id).await.unwrap().stop(StoppedBy::Person).await.unwrap();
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
    hub.stop_chat(id.clone(), StoppedBy::Person).await.unwrap();
    drop(hub);

    let hub = hub_in_again(dir.path());
    let repeated = dispatch::handle::<ClientResponse>(&hub, &link, durable("send"), send()).await.unwrap();
    assert_eq!(repeated, ClientResponse::Ok);
    let client = hub.seven_for_test("first", tokio::runtime::Handle::current());
    let controls = protocol::client::chat_controls::ChatControlsClient::new(client.clone());
    let prompts = protocol::client::prompts::PromptsClient::new(client);
    assert!(!controls.state(id.clone()).snapshot().await.unwrap().delivery.has_pending);
    assert!(prompts.queue(id.clone(), None).snapshot().await.unwrap().rows.is_empty());
    // Withdrawing the reply opened the question again, with its answers to edit.
    assert_eq!(hub.store().open_question(&id, &"q".into()).unwrap().draft, change("Release").answers);
}
