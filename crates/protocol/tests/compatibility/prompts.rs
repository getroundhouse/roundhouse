//! A prompt's fields are those of the request, record or event that carries it, with its files as `attachments`, as
//! stored rows hold it and every peer reads and writes it.

use protocol::attachment::{Attachment, MediaType};
use protocol::client::queue::SessionQueue;
use protocol::client::{ClientFrame, ClientRequest, agent};
use protocol::event::EventBody;
use protocol::frame;
use protocol::model::{
    AttachmentId, FollowNews, FollowUntil, Place, PromptDrop, PromptLine, PullRequestNumber, QueueRemovalReason,
    QueuedCompaction, QueuedPrompt, RevisionNumber, Seq, SetupStatus,
};
use protocol::prompt::{Prompt, PromptFrom};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

fn keeps_its_json_form<T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug>(form: &Value, value: &T) {
    assert_eq!(&serde_json::from_value::<T>(form.clone()).unwrap(), value, "{form} reads as it did");
    assert_eq!(&serde_json::to_value(value).unwrap(), form, "{value:?} writes as it did");
}

pub(super) fn log() -> Attachment {
    Attachment { id: "a1".into(), name: "build.log".into(), media_type: MediaType::Text, size_bytes: 3 }
}

fn log_form() -> Value {
    json!({"id": "a1", "name": "build.log", "media_type": "text/plain", "size_bytes": 3})
}

#[test]
fn a_prompt_sent_keeps_its_form() {
    let sent = json!({"id": 1, "request": {
        "method": "session_prompt", "id": "s", "client_msg_id": "m", "text": "why?", "attachments": ["a1"],
    }});
    let prompt = Prompt::carrying("why?", vec![AttachmentId::from("a1")]);
    let request =
        ClientRequest::SessionPrompt(agent::SessionPrompt { id: "s".into(), client_msg_id: Some("m".into()), prompt });
    keeps_its_json_form(&sent, &ClientFrame { id: 1, request });

    // One said out loud says so, and one typed leaves it out, as above, so a prompt stored before `spoken` reads as
    // typed.
    let spoken = json!({"id": 1, "request": {
        "method": "session_prompt", "id": "s", "client_msg_id": "m", "text": "is it done?", "spoken": true,
    }});
    let prompt = Prompt::new("is it done?").said_out_loud();
    let request =
        ClientRequest::SessionPrompt(agent::SessionPrompt { id: "s".into(), client_msg_id: Some("m".into()), prompt });
    keeps_its_json_form(&spoken, &ClientFrame { id: 1, request });

    // As a client writes a prompt that carries no file and has no ID.
    let older = br#"{"id":2,"request":{"method":"session_prompt","id":"s","text":"hi","client_msg_id":null}}"#;
    let request = ClientRequest::SessionPrompt(agent::SessionPrompt {
        id: "s".into(),
        client_msg_id: None,
        prompt: Prompt::new("hi"),
    });
    assert_eq!(frame::decode::<ClientFrame>(older).unwrap(), ClientFrame { id: 2, request });
}

#[test]
fn a_prompt_queued_keeps_its_form() {
    let queued = json!({"id": 1, "request": {
        "method": "session_queue", "id": "s", "client_msg_id": "m", "text": "", "attachments": ["a1"],
    }});
    let prompt = Prompt::carrying("", vec![AttachmentId::from("a1")]);
    let request = ClientRequest::SessionQueue(SessionQueue { id: "s".into(), client_msg_id: "m".into(), prompt });
    keeps_its_json_form(&queued, &ClientFrame { id: 1, request });

    let bare = json!({"id": 1, "request": {"method": "session_queue", "id": "s", "client_msg_id": "m", "text": "go"}});
    let prompt = Prompt::new("go");
    let request = ClientRequest::SessionQueue(SessionQueue { id: "s".into(), client_msg_id: "m".into(), prompt });
    keeps_its_json_form(&bare, &ClientFrame { id: 1, request });
}

/// A session's stored row holds its queue in this form.
fn older_prompt(id: &str, prompt: Prompt<Attachment>, from: PromptFrom) -> QueuedPrompt {
    QueuedPrompt { client_msg_id: id.into(), prompt, from, intent: None, compaction: None }
}

#[test]
fn a_queued_prompt_keeps_its_intent_when_the_person_edits_another_chats_message() {
    use protocol::model::{QueueDelivery, QueueIntent};

    let form = json!({
        "client_msg_id": "m", "text": "edited", "intent": {"origin": "chat", "delivery": "queue"}
    });
    let prompt = QueuedPrompt {
        intent: Some(QueueIntent::chat(QueueDelivery::Queue)),
        ..older_prompt("m", Prompt::new("edited"), PromptFrom::Person)
    };
    keeps_its_json_form(&form, &prompt);
}

#[test]
fn a_queued_prompt_on_its_session_s_record_keeps_its_form() {
    let with_files = json!({"client_msg_id": "m", "text": "why?", "attachments": [log_form()]});
    keeps_its_json_form(&with_files, &older_prompt("m", Prompt::carrying("why?", vec![log()]), PromptFrom::Person));

    let bare = json!({"client_msg_id": "m", "text": "go"});
    keeps_its_json_form(&bare, &older_prompt("m", Prompt::new("go"), PromptFrom::Person));

    let answering = json!({"client_msg_id": "m", "text": "I chose B", "from": {"from": "proposal_response", "proposal": "p", "revision": 1}});
    let from = PromptFrom::ProposalResponse { by: None, proposal: "p".into(), revision: RevisionNumber::FIRST };
    keeps_its_json_form(&answering, &older_prompt("m", Prompt::new("I chose B"), from));

    let compacting = json!({"client_msg_id": "m", "text": "/compact The API", "compaction": {"keeping": "The API"}});
    keeps_its_json_form(
        &compacting,
        &QueuedPrompt {
            intent: None,
            client_msg_id: "m".into(),
            prompt: Prompt::new("/compact The API"),
            from: PromptFrom::Person,
            compaction: Some(QueuedCompaction { keeping: Some("The API".into()) }),
        },
    );
}

#[test]
fn a_recorded_prompt_keeps_its_form() {
    let recorded = json!({"type": "user_prompt", "client_msg_id": "m", "text": "", "attachments": [log_form()]});
    let body = EventBody::UserPrompt {
        client_msg_id: Some("m".into()),
        prompt: Prompt::carrying("", vec![log()]),
        from: PromptFrom::Person,
    };
    keeps_its_json_form(&recorded, &body);

    let bare = json!({"type": "user_prompt", "client_msg_id": null, "text": "hi"});
    keeps_its_json_form(
        &bare,
        &EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("hi"), from: PromptFrom::Person },
    );

    // As the hub records the one it writes to tell the agent the answer to a proposal.
    let answering = json!({
        "type": "user_prompt",
        "client_msg_id": "m",
        "text": "I chose B",
        "from": {"from": "proposal_response", "proposal": "p", "revision": 1},
    });
    let body = EventBody::UserPrompt {
        client_msg_id: Some("m".into()),
        prompt: Prompt::new("I chose B"),
        from: PromptFrom::ProposalResponse { by: None, proposal: "p".into(), revision: RevisionNumber::FIRST },
    };
    keeps_its_json_form(&answering, &body);

    // As the log keeps one recorded before prompts carried `client_msg_id`.
    let oldest: EventBody = frame::decode(br#"{"type":"user_prompt","text":"hi"}"#).unwrap();
    assert_eq!(
        oldest,
        EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("hi"), from: PromptFrom::Person }
    );
}

/// A line that doesn't say who wrote it reads as the person's.
#[test]
fn a_prompt_line_says_who_wrote_it_but_for_the_person() {
    let line = |text: &str, from| PromptLine::new(Seq::new(7), text, 0).placed(Place::new(6)).written_by(from);
    let theirs = json!({"seq": 7, "place": 6, "text": "Fix it", "files": 0});
    keeps_its_json_form(&theirs, &line("Fix it", PromptFrom::Person));

    let answer = json!({
        "seq": 7,
        "place": 6,
        "text": "I chose B",
        "files": 0,
        "from": {"from": "proposal_response", "proposal": "p", "revision": 1},
    });
    keeps_its_json_form(
        &answer,
        &line(
            "I chose B",
            PromptFrom::ProposalResponse { by: None, proposal: "p".into(), revision: RevisionNumber::FIRST },
        ),
    );
}

fn seven() -> PullRequestNumber {
    PullRequestNumber::try_from(7).unwrap()
}

/// The log keeps what happened as the hub told it, so each kind of news keeps its form.
#[test]
fn the_news_of_a_follow_keeps_its_form() {
    let pull_request = seven;
    let every = [
        (
            FollowNews::ChecksFailed { pull_request: pull_request(), checks: vec!["test".into(), "lint".into()] },
            json!({"happened": "checks_failed", "pull_request": 7, "checks": ["test", "lint"]}),
        ),
        (FollowNews::Conflicts { pull_request: pull_request() }, json!({"happened": "conflicts", "pull_request": 7})),
        (
            FollowNews::ChangesRequested { pull_request: pull_request() },
            json!({"happened": "changes_requested", "pull_request": 7}),
        ),
        (
            FollowNews::LeftQueue { pull_request: pull_request(), reason: None },
            json!({"happened": "left_queue", "pull_request": 7}),
        ),
        (
            FollowNews::LeftQueue { pull_request: pull_request(), reason: Some(QueueRemovalReason::Unknown) },
            json!({"happened": "left_queue", "pull_request": 7, "reason": "unknown"}),
        ),
        (
            FollowNews::LeftQueue { pull_request: pull_request(), reason: Some(QueueRemovalReason::Manual) },
            json!({"happened": "left_queue", "pull_request": 7, "reason": "manual"}),
        ),
        (FollowNews::Draft { pull_request: pull_request() }, json!({"happened": "draft", "pull_request": 7})),
        (
            FollowNews::NeedsRebase { pull_request: pull_request() },
            json!({"happened": "needs_rebase", "pull_request": 7}),
        ),
        (
            FollowNews::StackChanged { pull_request: pull_request() },
            json!({"happened": "stack_changed", "pull_request": 7}),
        ),
        (
            FollowNews::Unavailable { pull_request: Some(pull_request()) },
            json!({"happened": "unavailable", "pull_request": 7}),
        ),
        (FollowNews::Unavailable { pull_request: None }, json!({"happened": "unavailable"})),
        (
            FollowNews::Reached { until: FollowUntil::RequiredChecks, pull_requests: vec![pull_request()] },
            json!({"happened": "reached", "until": "required_checks", "pull_requests": [7]}),
        ),
        (FollowNews::Closed { pull_request: pull_request() }, json!({"happened": "closed", "pull_request": 7})),
        (FollowNews::Gone { pull_request: pull_request() }, json!({"happened": "gone", "pull_request": 7})),
        (
            FollowNews::TimedOut { pull_requests: vec![pull_request()] },
            json!({"happened": "timed_out", "pull_requests": [7]}),
        ),
        (
            FollowNews::StoppedByPerson { pull_requests: vec![pull_request()], workspace: None },
            json!({"happened": "stopped_by_person", "pull_requests": [7]}),
        ),
    ];

    for (news, form) in every {
        keeps_its_form_as_news(news, &form);
    }
}

fn keeps_its_form_as_news(news: FollowNews, form: &serde_json::Value) {
    let from = PromptFrom::Follow { follow: "f".into(), news };
    keeps_its_json_form(&json!({"from": "follow", "follow": "f", "news": form}), &from);
}

/// As the news of a follow of pull requests does.
#[test]
fn the_news_of_a_starts_follow_keeps_its_form() {
    let every = [
        (
            FollowNews::StoppedByPerson { pull_requests: Vec::new(), workspace: Some("w-lisbon".into()) },
            json!({"happened": "stopped_by_person", "pull_requests": [], "workspace": "w-lisbon"}),
        ),
        (
            FollowNews::PromptTaken {
                chat_follow_id: None,
                workspace: "w-lisbon".into(),
                session: "s-lisbon".into(),
                setup: SetupStatus::Failed { code: Some(1) },
            },
            json!({"happened": "prompt_taken", "workspace": "w-lisbon", "session": "s-lisbon",
                "setup": {"state": "failed", "code": 1}}),
        ),
        (
            FollowNews::PromptDropped {
                chat_follow_id: None,
                workspace: "w-lisbon".into(),
                session: None,
                why: PromptDrop::Archived,
            },
            json!({"happened": "prompt_dropped", "workspace": "w-lisbon", "why": "archived"}),
        ),
        (
            FollowNews::SettingsRefused {
                chat_follow_id: None,
                workspace: "w-lisbon".into(),
                session: "s-lisbon".into(),
                why: "claude doesn't offer gpt-9 in this project".into(),
            },
            json!({"happened": "settings_refused", "workspace": "w-lisbon", "session": "s-lisbon",
                "why": "claude doesn't offer gpt-9 in this project"}),
        ),
        (
            FollowNews::ChatNotStarted {
                chat_follow_id: None,
                workspace: "w-lisbon".into(),
                why: "the store couldn't be written".into(),
            },
            json!({"happened": "chat_not_started", "workspace": "w-lisbon", "why": "the store couldn't be written"}),
        ),
        (
            FollowNews::NotMade {
                workspace: "w-lisbon".into(),
                name: "lisbon".into(),
                why: "couldn't find origin/nope".into(),
            },
            json!({"happened": "not_made", "workspace": "w-lisbon", "name": "lisbon",
                "why": "couldn't find origin/nope"}),
        ),
        (
            FollowNews::CutOff { workspace: "w-lisbon".into(), name: "lisbon".into() },
            json!({"happened": "cut_off", "workspace": "w-lisbon", "name": "lisbon"}),
        ),
    ];

    for (news, form) in every {
        keeps_its_form_as_news(news, &form);
    }
}

#[test]
fn why_a_start_dropped_its_prompt_keeps_its_form() {
    let drops = [
        (PromptDrop::Archived, "archived"),
        (PromptDrop::ChatClosed, "chat_closed"),
        (PromptDrop::Removed, "removed"),
        (PromptDrop::NotTaken, "not_taken"),
    ];
    for (why, name) in drops {
        let dropped = FollowNews::PromptDropped {
            chat_follow_id: None,
            workspace: "w-lisbon".into(),
            session: Some("s-lisbon".into()),
            why,
        };
        let form = json!({"happened": "prompt_dropped", "workspace": "w-lisbon", "session": "s-lisbon", "why": name});
        keeps_its_json_form(&form, &dropped);
    }
}

/// As the hub queues the prompt that tells the news, and records it as it's sent. News a newer hub told, of a kind or
/// with a value this build doesn't know, still reads as news of its follow, in both.
#[test]
fn a_prompt_telling_the_news_of_a_follow_keeps_its_form() {
    let gone = json!({"from": "follow", "follow": "f", "news": {"happened": "gone", "pull_request": 7}});
    let from = || PromptFrom::Follow { follow: "f".into(), news: FollowNews::Gone { pull_request: seven() } };
    let text = "#7 is gone from GitHub, which ended roundhouse://follow/f";
    let queued = json!({"client_msg_id": "m", "text": text, "from": gone});
    keeps_its_json_form(&queued, &older_prompt("m", Prompt::new(text), from()));
    let recorded = json!({"type": "user_prompt", "client_msg_id": "m", "text": text, "from": gone});
    keeps_its_json_form(
        &recorded,
        &EventBody::UserPrompt { client_msg_id: Some("m".into()), prompt: Prompt::new(text), from: from() },
    );

    let newer = [
        (json!({"happened": "reverted", "pull_request": 7, "by": "a"}), FollowNews::Unknown),
        (
            json!({"happened": "reached", "until": "deployed"}),
            FollowNews::Reached { until: FollowUntil::Unknown, pull_requests: Vec::new() },
        ),
        (
            json!({"happened": "prompt_dropped", "workspace": "w-lisbon", "session": "s-lisbon", "why": "expired"}),
            FollowNews::PromptDropped {
                chat_follow_id: None,
                workspace: "w-lisbon".into(),
                session: Some("s-lisbon".into()),
                why: PromptDrop::Unknown,
            },
        ),
    ];
    for (news, reads_as) in newer {
        let newer = json!({"from": "follow", "follow": "f", "news": news});
        let queued: QueuedPrompt =
            serde_json::from_value(json!({"client_msg_id": "m", "text": text, "from": newer})).unwrap();
        let recorded: EventBody =
            serde_json::from_value(json!({"type": "user_prompt", "client_msg_id": "m", "text": text, "from": newer}))
                .unwrap();

        let told = PromptFrom::Follow { follow: "f".into(), news: reads_as };
        assert_eq!(queued.from, told, "{news} reads, queued");
        let EventBody::UserPrompt { from, .. } = recorded else { panic!("a prompt") };
        assert_eq!(from, told, "{news} reads, recorded");
    }
}

/// As the hub queues the prompt another chat's agent wrote, under the ID of the follow of the start it was written
/// for, records it as it's sent, and lists it among the chat's prompts.
#[test]
fn a_prompt_another_chat_sent_keeps_its_form() {
    let sent_by = json!({"from": "session", "session": "s-split"});
    let from = || PromptFrom::Session { session: "s-split".into() };
    let text = "Move the JSON parser";

    let queued = json!({"client_msg_id": "start:f-1", "text": text, "from": sent_by});
    keeps_its_json_form(&queued, &older_prompt("start:f-1", Prompt::new(text), from()));
    let recorded = json!({"type": "user_prompt", "client_msg_id": "start:f-1", "text": text, "from": sent_by});
    keeps_its_json_form(
        &recorded,
        &EventBody::UserPrompt { client_msg_id: Some("start:f-1".into()), prompt: Prompt::new(text), from: from() },
    );
    let line = json!({"seq": 7, "place": 6, "text": text, "files": 0, "from": sent_by});
    keeps_its_json_form(&line, &PromptLine::new(Seq::new(7), text, 0).placed(Place::new(6)).written_by(from()));
}
