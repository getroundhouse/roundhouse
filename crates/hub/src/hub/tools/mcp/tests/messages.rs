use protocol::capability::Control;
use protocol::event::{AgentRunState, EventBody, TurnOutcome};
use protocol::fixtures::{allow_once, approval_request, to_run, turn_ended};
use protocol::link::Link;
use protocol::model::{Seq, SessionId};
use protocol::prompt::{Prompt, PromptFrom};
use protocol::worker::WorkerRequest;
use serde_json::{Value, json};

use super::*;
use crate::attachment_files::FileFor;
use crate::hub::stand_in_workers::{Asked, TIMEOUT, a_chat, hub_with_stand_in_workers, the_agent_says};

struct Working {
    server: Server,
    asked: std::sync::Arc<Asked>,
    id: SessionId,
    chat: String,
}

impl Working {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_with_stand_in_workers(dir.path());
        let (_, chat) = a_chat(&hub).await;
        let id = chat.id;
        let (seq, _) = hub.session_prompt(id.clone(), None, Prompt::new("work"), None).await.unwrap();
        waiting::task::until(TIMEOUT, "working", || !asked.prompts_given(&id).is_empty()).await;
        the_agent_says(&hub, &asked, &id, [EventBody::PromptTaken { prompt: seq }]).await;
        let server = Server { hub, dir, link: super::chats::with_log() };
        Self { server, asked, chat: Link::Session(id.clone()).to_string(), id }
    }

    async fn call(&self, key: &str, name: &str, args: &Value) -> Value {
        let call = body("tools/call", &json!({"name":name,"arguments":args}));
        let answer = self.server.forward(key, said(), &call).await;
        answer["result"].clone()
    }

    async fn success(&self, key: &str, name: &str, args: &Value) -> Value {
        let result = self.call(key, name, args).await;
        assert_eq!(result["isError"], false, "{result}");
        let record = &result["structuredContent"];
        assert_eq!(result["content"][0]["text"], record.to_string());
        record.clone()
    }

    async fn given(&self, count: usize) -> Vec<Seq> {
        waiting::task::until(TIMEOUT, "delivery", || self.asked.prompts_given(&self.id).len() >= count).await;
        self.asked.prompts_given(&self.id)
    }

    fn prompts(&self) -> Vec<(String, PromptFrom)> {
        self.server
            .hub
            .store
            .read_events(&self.id, Seq::FIRST, 100, u64::MAX, false)
            .unwrap()
            .into_iter()
            .filter_map(|e| {
                let EventBody::UserPrompt { prompt, from, .. } = e.body else { return None };
                Some((prompt.text, from))
            })
            .collect()
    }
}

#[tokio::test]
async fn a_steer_reaches_a_working_chat_once_and_doesnt_count_as_the_person() {
    let w = Working::new().await;
    let store = &w.server.hub.store;
    let before = store.get_session(&w.id).unwrap().session;
    let first_follow = w.success("watch", "follow_chat", &json!({"chat":w.chat})).await;
    let args = json!({"chat":w.chat,"text":"Look at the logs","files":["parser.log"],"follow":false});
    let send = || w.success("same", "prompt_chat", &args);
    let (first, again) = tokio::join!(send(), send());
    assert_eq!(first, json!({"chat":w.chat,"delivery":"sent","status":"working"}));
    assert_eq!(first, again);
    assert_eq!(w.given(2).await.len(), 2);
    let open = store.get_session(&"s".into()).unwrap().session.follows;
    assert_eq!(open.len(), 1);
    assert_eq!(first_follow["follow_id"], open[0].id.as_str());
    let after = store.get_session(&w.id).unwrap().session;
    assert_eq!(after.user_active_at_ms, before.user_active_at_ms);
    assert_eq!(w.prompts()[1], ("Look at the logs".into(), PromptFrom::Session { session: "s".into() }));
    assert!(after.queued.is_empty());
    assert_eq!(
        w.asked.requests(|r| {
            let WorkerRequest::AttachmentWrite(write) = r else { return None };
            Some(write.data.as_slice().to_vec())
        }),
        [b"oops".to_vec()]
    );
}

#[tokio::test]
async fn both_wait_for_an_approval_but_only_the_steer_goes_when_its_answered() {
    let w = Working::new().await;
    let hub = &w.server.hub;
    let mut claims = protocol::capability::Capabilities::default();
    claims.approvals.requests = Some(protocol::capability::approvals::Requests { parts: Vec::new(), kept: Vec::new() });
    the_agent_says(
        hub,
        &w.asked,
        &w.id,
        [protocol::fixtures::started_claiming(claims), approval_request("a", to_run("ls")).into()],
    )
    .await;
    let later = json!({"chat":w.chat,"text":"later","deliver":"queue"});
    let queued = w.success("later", "prompt_chat", &later).await;
    let steer = json!({"chat":w.chat,"text":"first"});
    let waiting = w.success("first", "prompt_chat", &steer).await;
    assert_eq!(waiting["status"], "waiting");
    assert_eq!(waiting["delivery"], "queued");
    assert_eq!(queued["delivery"], "queued");
    let now = json!({"chat":queued["chat"],"queued_prompt_id":queued["queued_prompt_id"],"action":"send_now"});
    assert_eq!(w.call("now", "change_chat_queue", &now).await["isError"], true);
    let id = waiting["queued_prompt_id"].as_str().unwrap().into();
    hub.session_change_queued(w.id.clone(), id, "first, edited".into()).await.unwrap();
    assert_eq!(w.prompts().len(), 1);
    hub.session_decide(w.id.clone(), "a".into(), allow_once()).await.unwrap();
    let seq = w.given(2).await[1];
    assert_eq!(w.prompts()[1], ("first, edited".into(), PromptFrom::Person));
    assert_eq!(w.success("first", "prompt_chat", &steer).await["delivery"], "sent");
    assert_eq!(hub.store.queue(&w.id).unwrap().len(), 1);
    the_agent_says(
        hub,
        &w.asked,
        &w.id,
        [
            EventBody::PromptTaken { prompt: seq },
            turn_ended(TurnOutcome::Success),
            EventBody::AgentState { state: AgentRunState::Idle },
        ],
    )
    .await;
    let last = w.given(3).await[2];
    assert_eq!(w.prompts()[2].0, "later");
    assert_eq!(
        w.asked.requests(|r| {
            let WorkerRequest::AgentControl(a) = r else { return None };
            let Control::Prompt { prompt, seq, .. } = &a.control else { return None };
            (*seq == last).then_some(prompt.separate_turn)
        }),
        [true]
    );
}

#[tokio::test]
async fn the_same_queued_prompt_id_in_two_chats_changes_only_in_the_named_chat() {
    let w = Working::new().await;
    let hub = &w.server.hub;
    let (_, other) = a_chat(hub).await;
    hub.session_prompt(other.id.clone(), None, Prompt::new("work"), None).await.unwrap();
    let id = protocol::model::ClientMessageId::from("same/id");
    for chat in [&w.id, &other.id] {
        hub.session_queue(chat.clone(), id.clone(), Prompt::new("original"), None).await.unwrap();
    }

    let edit = json!({"chat":w.chat, "queued_prompt_id":id, "action":"edit", "text":"revised"});
    w.success("edit", "change_chat_queue", &edit).await;
    assert_eq!(hub.store.queue(&w.id).unwrap()[0].prompt.text, "revised");
    assert_eq!(hub.store.queue(&other.id).unwrap()[0].prompt.text, "original");
}

#[tokio::test]
async fn changing_the_text_names_the_last_writer_without_turning_a_queued_prompt_into_a_steer() {
    let w = Working::new().await;
    let hub = &w.server.hub;
    let id = protocol::model::ClientMessageId::from("message-1");
    hub.session_queue(w.id.clone(), id.clone(), Prompt::new("original"), None).await.unwrap();
    let edit = |text: &str| json!({"chat":w.chat,"queued_prompt_id":id,"action":"edit","text":text});
    w.success("same", "change_chat_queue", &edit("original")).await;
    assert!(hub.store.queue(&w.id).unwrap()[0].from.is_person());

    w.success("edit", "change_chat_queue", &edit("revised")).await;
    let author = PromptFrom::Session { session: "s".into() };
    assert_eq!(hub.store.queue(&w.id).unwrap()[0].from, author);
    w.success("steer", "prompt_chat", &json!({"chat":w.chat,"text":"urgent"})).await;
    assert_eq!(w.prompts()[1].0, "urgent");
    let waiting = hub.store.queue(&w.id).unwrap();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].client_msg_id, id);
    let same = hub.session_change_queued(w.id.clone(), id.clone(), "revised".into()).await.unwrap();
    assert_eq!(same.queued[0].from, author);
    hub.session_change_queued(w.id.clone(), id.clone(), "my revision".into()).await.unwrap();
    hub.session_send_queued(w.id.clone(), id).await.unwrap();
    assert_eq!(w.prompts()[2], ("my revision".into(), PromptFrom::Person));
}

#[tokio::test]
async fn editing_and_sending_a_queued_message_keeps_its_place_until_sent_and_rejects_late_changes() {
    let w = Working::new().await;
    let args = json!({"chat":w.chat,"text":"first","deliver":"queue"});
    let sent = w.success("q", "prompt_chat", &args).await;
    let prompt = sent["queued_prompt_id"].as_str().unwrap();
    assert!(sent.get("prompt").is_none());
    let chat = w.success("read", "get_chat", &json!({"chat":w.chat})).await;
    assert_eq!(chat["queued"][0]["queued_prompt_id"], prompt);
    let edit = json!({"chat":sent["chat"],"queued_prompt_id":prompt,"action":"edit","text":"revised"});
    w.success("edit", "change_chat_queue", &edit).await;
    let now = json!({"chat":sent["chat"],"queued_prompt_id":prompt,"action":"send_now"});
    w.success("now", "change_chat_queue", &now).await;
    w.success("now", "change_chat_queue", &now).await;
    assert_eq!(w.call("late", "change_chat_queue", &edit).await["isError"], true);
    assert_eq!(w.call("again", "change_chat_queue", &now).await["isError"], true);
    let last = w.given(2).await[1];
    assert_eq!(w.prompts()[1].0, "revised");
    assert_eq!(
        w.asked.requests(|r| {
            let WorkerRequest::AgentControl(a) = r else { return None };
            let Control::Prompt { prompt, seq, .. } = &a.control else { return None };
            (*seq == last).then_some(prompt.separate_turn)
        }),
        [false]
    );
}

#[tokio::test]
async fn removing_a_queued_message_releases_its_file_and_retries_do_not_bring_it_back() {
    let w = Working::new().await;
    let args = json!({"chat":w.chat,"text":"later","files":["parser.log"],"deliver":"queue"});
    let queued = w.success("q", "prompt_chat", &args).await;
    let folder = FileFor::Session(w.id.clone());
    let hub = &w.server.hub;
    let original = hub.store.queue(&w.id).unwrap().remove(0);
    let file = original.prompt.files[0].id.clone();
    hub.session_change_queued(w.id.clone(), original.client_msg_id, "edited".into()).await.unwrap();
    assert_eq!(hub.file_read(folder.clone(), file.clone()).await.unwrap().as_slice(), b"oops");
    let remove = json!({"chat":queued["chat"],"queued_prompt_id":queued["queued_prompt_id"],"action":"remove"});
    w.success("remove", "change_chat_queue", &remove).await;
    w.success("remove", "change_chat_queue", &remove).await;
    assert_eq!(w.call("late", "change_chat_queue", &remove).await["isError"], true);
    assert_eq!(w.call("q", "prompt_chat", &args).await["isError"], true);
    assert!(hub.store.queue(&w.id).unwrap().is_empty());
    assert_eq!(hub.attachment_files.read(&folder, &file).await.unwrap(), None);
    assert!(hub.file_read(folder, file).await.is_err());
}

#[tokio::test]
async fn a_retry_after_restart_finds_the_queued_message_without_asking_for_its_file_again() {
    use crate::hub::stand_in_workers::hub_with_stand_in_workers_reading;
    use crate::worker_link::WorkerLink;

    let mut w = Working::new().await;
    let args = json!({"chat":w.chat,"text":"keep this","files":["parser.log"],"deliver":"queue","follow":true});
    let first = w.success("q", "prompt_chat", &args).await;
    drop(w.server.hub);
    let (hub, asked) =
        hub_with_stand_in_workers_reading(w.server.dir.path(), crate::hub::tests::NO_GITHUB, true, |_| None);
    w.server.hub = hub;
    w.asked = asked;
    w.server.link = WorkerLink::unconnected();

    let again = w.success("q", "prompt_chat", &args).await;
    assert_eq!(again["queued_prompt_id"], first["queued_prompt_id"]);
    assert!(first["follow_id"].is_string());
    assert_eq!(first["follow_id"], again["follow_id"]);
    assert_eq!(w.server.hub.store.queue(&w.id).unwrap().len(), 1);
    let other = json!({"chat":w.chat,"text":"another message"});
    assert_eq!(w.call("q", "prompt_chat", &other).await["isError"], true);
}

#[tokio::test]
async fn an_agent_cannot_reach_a_closed_chat_or_a_chat_in_another_project() {
    let w = Working::new().await;
    let hub = &w.server.hub;
    let (_, closed) = a_chat(hub).await;
    hub.session_close(closed.id.clone()).await.unwrap();
    hub.store.add_project(&"other".into(), &"repo-other".into(), "other", "/other", 0).unwrap();
    let mut workspace = protocol::fixtures::workspace("elsewhere");
    workspace.project_id = "other".into();
    workspace.path = Some("/other".into());
    hub.store.insert_workspace(&workspace, &crate::store::WorkspacePlacement::local_checkout("/other"), None).unwrap();
    let mut foreign = hub.store.get_session(&"s".into()).unwrap();
    foreign.session.id = "foreign".into();
    foreign.session.workspace_id = workspace.id;
    hub.store.insert_session(&foreign, None).unwrap();
    for chat in [closed.id, foreign.session.id] {
        let ask = json!({"chat":Link::Session(chat.clone()).to_string(),"text":"Do this","files":["unread"]});
        let sent = w.call(chat.as_str(), "prompt_chat", &ask).await;
        assert_eq!(sent["isError"], true);
        let change = json!({"chat":ask["chat"],"queued_prompt_id":"a","action":"remove"});
        let result = w.call(chat.as_str(), "change_chat_queue", &change).await;
        assert_eq!(result["isError"], true);
        assert_eq!(sent["content"], result["content"]);
        let refused = w.call(chat.as_str(), "follow_chat", &json!({"chat":ask["chat"]})).await;
        assert_eq!(sent["content"], refused["content"]);
    }
}

#[tokio::test]
async fn the_tools_refuse_the_calling_chat_and_only_an_edit_takes_text() {
    let server = Server::new();
    for (name, args, code) in [
        ("follow_chat", json!({"chat":"roundhouse://chat/s"}), "refused"),
        ("follow_chat", json!({"chat":"roundhouse://chat/s","until":"turn_end"}), "invalid_input"),
        ("prompt_chat", json!({"chat":"roundhouse://chat/s","text":"Go"}), "refused"),
        ("prompt_chat", json!({"chat":"roundhouse://chat/s","text":"Go","follow":"true"}), "invalid_input"),
        ("prompt_chat", json!({"chat":"roundhouse://chat/s","text":"Go","deliver":"now"}), "invalid_input"),
        ("prompt_chat", json!({"chat":"roundhouse://workspace/w","text":"Go"}), "invalid_input"),
        ("change_chat_queue", json!({"prompt":"roundhouse://chat/s/queued/a","action":"remove"}), "invalid_input"),
        ("change_chat_queue", json!({"queued_prompt_id":"a","action":"remove"}), "invalid_input"),
        ("change_chat_queue", json!({"chat":"roundhouse://chat/s","action":"remove"}), "invalid_input"),
        (
            "change_chat_queue",
            json!({"chat":"roundhouse://chat/s","queued_prompt_id":"","action":"remove"}),
            "invalid_input",
        ),
        (
            "change_chat_queue",
            json!({"chat":"roundhouse://chat/s","queued_prompt_id":"a","action":"edit"}),
            "invalid_input",
        ),
        (
            "change_chat_queue",
            json!({"chat":"roundhouse://chat/s","queued_prompt_id":"a","action":"remove","text":"x"}),
            "invalid_input",
        ),
        (
            "change_chat_queue",
            json!({"chat":"roundhouse://chat/s","queued_prompt_id":"a","action":"send_now"}),
            "refused",
        ),
        (
            "change_chat_queue",
            json!({"chat":"roundhouse://chat/s","queued_prompt_id":"a","action":"send_now","text":null}),
            "invalid_input",
        ),
    ] {
        let call = body("tools/call", &json!({"name":name,"arguments":args}));
        let result = &answered(&server, &said(), &call).await.to_json()["result"];
        assert_eq!(result["isError"], true, "{result}");
        assert!(result.get("structuredContent").is_none());
        let problem: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(problem["code"], code);
    }
}

#[tokio::test]
async fn removing_a_message_is_quiet_and_the_next_turn_still_reaches_the_same_follower() {
    let w = Working::new().await;
    let request = json!({"chat":w.chat,"text":"Review","deliver":"queue","follow":true});
    let sent = w.success("send", "prompt_chat", &request).await;
    let follow = sent["follow_id"].as_str().unwrap();
    let target = json!({"chat":w.chat});
    let again = w.success("follow", "follow_chat", &target).await;
    assert_eq!(again, json!({"chat":w.chat,"follow_id":follow,"follow_ended":false}));
    let edit = json!({"chat":w.chat,"queued_prompt_id":sent["queued_prompt_id"],"action":"edit","text":"Read"});
    w.success("edit", "change_chat_queue", &edit).await;
    let remove = json!({"chat":w.chat,"queued_prompt_id":sent["queued_prompt_id"],"action":"remove"});
    w.success("remove", "change_chat_queue", &remove).await;
    let mine = w.success("read", "get_chat", &json!({})).await;
    assert_eq!(mine["follows"], json!([{"kind":"chat","chat":w.chat,"follow_id":follow}]));
    assert!(mine.get("queued").is_none(), "{mine}");

    the_agent_says(&w.server.hub, &w.asked, &w.id, [turn_ended(TurnOutcome::Success)]).await;
    let store = &w.server.hub.store;
    let source = || store.get_session(&"s".into()).unwrap().session;
    let news = || {
        store
            .read_events(&"s".into(), Seq::FIRST, 100, u64::MAX, false)
            .unwrap()
            .into_iter()
            .filter_map(|e| {
                let EventBody::UserPrompt { from, .. } = e.body else { return None };
                protocol::worker::reads::follow_prompt(&from)
            })
            .collect::<Vec<_>>()
    };
    let queued = source().queued;
    let notice = if queued.is_empty() {
        news()
    } else {
        queued.iter().filter_map(|q| protocol::worker::reads::follow_prompt(&q.from)).collect()
    };
    assert_eq!(notice.len(), 1, "{queued:?} {:?}", store.get_session(&w.id).unwrap().session.status);
    assert_eq!(notice[0]["happened"], "turn_ended");
    assert_eq!(notice[0]["follow_id"], follow);
    assert_eq!(notice[0]["follow_ended"], false);
    let read = w
        .success(
            "exchange",
            "get_transcript",
            &json!({"chat":w.chat,"before":notice[0]["get_transcript_before"],"turns":1}),
        )
        .await;
    assert_eq!(read["turns"][0]["end"], "success");
    let stopped = w.success("stop", "stop_following", &json!({"follow_id":follow})).await;
    assert_eq!(stopped["chat"], w.chat);
    assert_eq!(stopped["follow_ended"], true);
    let retry = w.success("follow", "follow_chat", &target).await;
    assert_eq!(retry["follow_id"], follow);
    assert_eq!(retry["follow_ended"], true);
    assert!(source().follows.is_empty());
}
