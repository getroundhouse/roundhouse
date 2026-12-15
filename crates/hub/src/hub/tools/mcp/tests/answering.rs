use protocol::link::Link;
use protocol::model::{OptionLetter, Proposal, RevisionNumber, SessionId};
use protocol::prompt::PromptFrom;
use protocol::worker::{Propose, Revise};
use serde_json::json;

use super::proposals::{ANSWER, GET};
use super::support::Working;

async fn propose(w: &Working, chat: &SessionId) -> Proposal {
    let hub = &w.server.hub;
    let workspace = hub.session_get(chat.clone()).await.unwrap().workspace_id;
    let mut proposed = protocol::fixtures::proposal("p").current.proposed;
    proposed.questions[0].options[1].letter = OptionLetter::read("C");
    let mut second = proposed.questions[0].clone();
    second.header = "Timing".into();
    second.text = "When?".into();
    proposed.questions.push(second);
    let args = Propose { proposed, call: None, key: "test".into(), images: vec![], attachments: vec![] };
    hub.propose(&workspace, chat.clone(), args).await.unwrap().proposal
}

#[tokio::test]
async fn another_chats_proposal_reply_reaches_the_asking_agent_once_and_keeps_its_author() {
    let w = Working::new().await;
    let hub = &w.server.hub;
    let made = propose(&w, &w.id).await;
    let link = Link::Proposal(made.id.clone()).to_string();
    let before = hub.session_get(w.id.clone()).await.unwrap().user_active_at_ms;
    let args = json!({"proposal":link,"revision":1,"note":"Check storage first.",
        "answers":[{"question":2,"text":"After setup"},{"question":1,"letter":"C"}]});
    let send = || w.success("send", ANSWER, &args);
    let (first, again) = tokio::join!(send(), send());
    assert_eq!(first, again);
    assert_eq!(first["answer_count"], 2);
    assert_eq!(first["chat"], w.chat);
    assert_eq!(w.given(2).await.len(), 2);
    let prompts = w.prompts();
    let (text, from) = &prompts[1];
    assert_eq!(
        from,
        &PromptFrom::ProposalResponse {
            proposal: made.id.clone(),
            revision: RevisionNumber::FIRST,
            by: Some("s".into())
        }
    );
    assert!(text.contains("roundhouse://chat/s") && text.contains("revision 1"), "{text}");
    assert_eq!(hub.session_get(w.id.clone()).await.unwrap().user_active_at_ms, before);
    let read = w.success("read", GET, &json!({"proposal":link})).await;
    assert_eq!(read["replied_by"], "roundhouse://chat/s");
    assert_eq!(read["answers"][0]["label"], "In each client");
    assert_eq!(read["answers"][1]["text"], "After setup");
    assert_eq!(read["note"], "Check storage first.");
    let search = json!({"query":"replied","chat":w.chat});
    let found = w.success("search", "search_transcript", &search).await;
    assert_eq!(found["hits"][0]["from"], "agent", "{found}");
    let prompts = w.success("review", "get_transcript", &json!({"chat":w.chat,"view":"prompts"})).await;
    assert!(!prompts.to_string().contains("replied to"));
    let next = Revise {
        id: made.id.clone(),
        proposed: made.current.proposed,
        changed: "Updated.".into(),
        call: None,
        key: "next".into(),
        images: vec![],
        attachments: vec![],
    };
    hub.revise(&w.id, next).await.unwrap();
    let newest = w.success("newest", GET, &json!({"proposal":link})).await;
    assert_eq!(newest["previous_response"]["replied_by"], "roundhouse://chat/s");
    assert!(newest.get("replied_by").is_none());
    let original = w.success("original", GET, &json!({"proposal":link,"revision":1})).await;
    assert_eq!(original["replied_by"], "roundhouse://chat/s");
    assert_eq!(original["answers"], read["answers"]);
    assert_eq!(w.call("stale", ANSWER, &args).await["isError"], true);
    let w = w.restarted();
    assert_eq!(w.success("send", ANSWER, &args).await, first);
    assert!(w.server.hub.store.get_proposal(&made.id).unwrap().current.response.is_none());
}

#[tokio::test]
async fn invalid_answers_leave_the_proposal_open_and_a_note_alone_uses_the_reply() {
    let w = Working::new().await;
    let link = Link::Proposal(propose(&w, &w.id).await.id).to_string();
    let own = Link::Proposal(propose(&w, &"s".into()).await.id).to_string();
    for (i, invalid) in [
        json!({"proposal":own,"revision":1,"note":"Mine"}),
        json!({"proposal":link,"revision":1,"by":"other","note":"Forged"}),
        json!({"proposal":link,"revision":1,"note":" "}),
        json!({"proposal":link,"revision":1,"answers":[{"question":1,"letter":"B"}]}),
        json!({"proposal":link,"revision":1,"answers":[{"question":3,"letter":"A"}]}),
        json!({"proposal":link,"revision":1,"answers":[{"question":1,"letter":"C","text":"both"}]}),
        json!({"proposal":link,"revision":1,"answers":[{"question":1,"letter":"C"},{"question":1,"text":"twice"}]}),
    ]
    .iter()
    .enumerate()
    {
        assert_eq!(w.call(&format!("bad-{i}"), ANSWER, invalid).await["isError"], true, "{invalid}");
    }
    let args = json!({"proposal":link,"revision":1,"note":"Check with dispatch."});
    let receipt = w.success("note", ANSWER, &args).await;
    assert_eq!(receipt["answer_count"], 0);
    assert_eq!(w.call("second", ANSWER, &args).await["isError"], true);
    let read = w.success("read", GET, &json!({"proposal":link})).await;
    assert_eq!(read["status"], "replied");
    assert_eq!(read["note"], "Check with dispatch.");
    assert_eq!(read["answers"], json!([]));
}

#[tokio::test]
async fn a_proposal_in_another_project_can_be_answered() {
    let w = Working::new().await;
    let chat = w.server.foreign_chat();
    let made = propose(&w, &chat.id).await;
    let link = Link::Proposal(made.id).to_string();
    let receipt = w.success("send", ANSWER, &json!({"proposal":link,"revision":1,"note":"Do it."})).await;
    assert_eq!(receipt["chat"], Link::Session(chat.id).to_string());
    let read = w.success("read", GET, &json!({"proposal":link})).await;
    assert_eq!(read["replied_by"], "roundhouse://chat/s");
}

#[tokio::test]
async fn a_proposal_in_a_closed_chat_cannot_be_answered() {
    let w = Working::new().await;
    let hub = &w.server.hub;
    let made = propose(&w, &w.id).await;
    hub.session_close(w.id.clone()).await.unwrap();
    let link = Link::Proposal(made.id.clone()).to_string();
    let input = json!({"proposal":link,"revision":1,"note":"Do it."});
    assert_eq!(w.call("closed", ANSWER, &input).await["isError"], true);
    assert!(hub.store.get_proposal(&made.id).unwrap().current.response.is_none());
}

#[tokio::test]
async fn removing_a_queued_partial_answer_takes_it_back_even_if_the_worker_retries() {
    use protocol::capability::Capabilities;
    use protocol::capability::approvals::Requests;
    use protocol::fixtures::{approval_request, started_claiming, to_run};

    let w = Working::new().await;
    let hub = &w.server.hub;
    let made = propose(&w, &w.id).await;
    let mut claims = Capabilities::default();
    claims.approvals.requests = Some(Requests { parts: vec![], kept: vec![] });
    crate::hub::stand_in_workers::the_agent_says(
        hub,
        &w.asked,
        &w.id,
        [started_claiming(claims), approval_request("wait", to_run("ls")).into()],
    )
    .await;
    let link = Link::Proposal(made.id.clone()).to_string();
    let args = json!({"proposal":link,"revision":1,"answers":[{"question":2,"text":"Tomorrow."}]});
    let sent = w.success("partial", ANSWER, &args).await;
    assert_eq!(sent["answer_count"], 1);
    let read = w.success("read", GET, &json!({"proposal":link})).await;
    assert_eq!(read["answers"][0]["question"], 2);
    let queued = hub.store.queue(&w.id).unwrap();
    let [prompt] = queued.as_slice() else { panic!("one queued reply") };
    assert!(matches!(&prompt.from,PromptFrom::ProposalResponse { by: Some(chat),.. } if chat.as_str()=="s"));
    hub.session_unqueue(w.id.clone(), prompt.client_msg_id.clone()).await.unwrap();
    assert_eq!(w.success("partial", ANSWER, &args).await, sent);
    assert!(hub.store.queue(&w.id).unwrap().is_empty());
    assert!(hub.store.get_proposal(&made.id).unwrap().current.response.is_none());
}
