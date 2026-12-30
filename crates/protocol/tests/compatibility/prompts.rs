//! A prompt's fields are those of the request, record or event that carries it, with its files as `attachments`, as
//! stored rows hold it and every peer reads and writes it.

use protocol::attachment::{Attachment, MediaType};
use protocol::event::EventBody;
use protocol::frame;
use protocol::model::{
    FailedCheck, FollowNews, FollowUntil, PromptDrop, PullRequestNumber, QueueRemovalReason, RevisionNumber,
    SetupStatus,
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
fn a_recorded_prompt_keeps_its_form() {
    let recorded = json!({"type": "user_prompt", "client_msg_id": "m", "text": "", "attachments": [log_form()]});
    let body = EventBody::UserPrompt {
        client_msg_id: Some("m".into()),
        prompt: Prompt::carrying("", vec![log()]),
        from: PromptFrom::Person,
    };
    keeps_its_json_form(&recorded, &body);

    let mut earlier = recorded;
    earlier["separate_turn"] = json!(true);
    assert_eq!(serde_json::from_value::<EventBody>(earlier).unwrap(), body);

    let queued: Prompt<Attachment> = serde_json::from_value(json!({"text": "hi", "separate_turn": true})).unwrap();
    keeps_its_json_form(&json!({"text": "hi"}), &queued);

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

fn seven() -> PullRequestNumber {
    PullRequestNumber::try_from(7).unwrap()
}

#[test]
fn a_check_failure_keeps_its_context_and_older_reports_keep_their_names() {
    keeps_its_form_as_news(
        FollowNews::CheckFailure {
            pull_request: seven(),
            checks: vec![FailedCheck { name: "test".into(), source: "ci".into(), required: Some(false) }],
            check_revision: Some("rev".into()),
            until: FollowUntil::Merged,
            early: true,
        },
        &json!({"happened":"check_failure","pull_request":7,"checks":[{"name":"test","source":"ci","required":false}],
            "check_revision":"rev","until":"merged","early":true}),
    );
    keeps_its_form_as_news(
        FollowNews::ChecksFailed { pull_request: seven(), checks: vec!["test".into(), "lint".into()] },
        &json!({"happened": "checks_failed", "pull_request": 7, "checks": ["test", "lint"]}),
    );
}

#[test]
fn closing_one_member_is_distinct_from_ending_the_follow() {
    let closed = FollowNews::PullRequestClosed { pull_request: seven() };
    let reopened = FollowNews::Reopened { pull_request: seven() };
    let finished = FollowNews::FinishedWithClosures {
        until: FollowUntil::Merged,
        satisfied: vec![PullRequestNumber::try_from(8).unwrap()],
        closed: vec![seven()],
        merged: vec![],
    };
    assert_eq!(closed.ends_it(), Some(false));
    assert_eq!(reopened.ends_it(), Some(false));
    assert_eq!(finished.ends_it(), Some(true));
    keeps_its_form_as_news(closed, &json!({"happened":"pull_request_closed","pull_request":7}));
    keeps_its_form_as_news(reopened, &json!({"happened":"reopened","pull_request":7}));
    keeps_its_form_as_news(
        finished,
        &json!({"happened":"finished_with_closures","until":"merged","satisfied":[8],"closed":[7]}),
    );
}

/// The log keeps what happened as the hub told it, so each kind of news keeps its form.
#[test]
fn the_news_of_a_follow_keeps_its_form() {
    let pull_request = seven;
    let every = [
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
            FollowNews::Reached {
                until: FollowUntil::RequiredChecks,
                pull_requests: vec![pull_request()],
                merged: vec![],
            },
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
                chat: "s-lisbon".into(),
                setup: SetupStatus::Failed { code: Some(1) },
            },
            json!({"happened": "prompt_taken", "workspace": "w-lisbon", "session": "s-lisbon",
                "setup": {"state": "failed", "code": 1}}),
        ),
        (
            FollowNews::PromptDropped {
                chat_follow_id: None,
                workspace: "w-lisbon".into(),
                chat: None,
                why: PromptDrop::Archived,
            },
            json!({"happened": "prompt_dropped", "workspace": "w-lisbon", "why": "archived"}),
        ),
        (
            FollowNews::SettingsRefused {
                chat_follow_id: None,
                workspace: "w-lisbon".into(),
                chat: "s-lisbon".into(),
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
        (PromptDrop::Unconfirmed, "unconfirmed"),
    ];
    for (why, name) in drops {
        let dropped = FollowNews::PromptDropped {
            chat_follow_id: None,
            workspace: "w-lisbon".into(),
            chat: Some("s-lisbon".into()),
            why,
        };
        let form = json!({"happened": "prompt_dropped", "workspace": "w-lisbon", "session": "s-lisbon", "why": name});
        keeps_its_json_form(&form, &dropped);
    }
}

/// As the hub records a prompt that tells the news. News a newer hub told, of a kind or
/// with a value this build doesn't know, still reads as news of its follow.
#[test]
fn a_prompt_telling_the_news_of_a_follow_keeps_its_form() {
    let gone = json!({"from": "follow", "follow": "f", "news": {"happened": "gone", "pull_request": 7}});
    let from = || PromptFrom::Follow { follow: "f".into(), news: FollowNews::Gone { pull_request: seven() } };
    let text = "#7 is gone from GitHub, which ended roundhouse://follow/f";
    let recorded = json!({"type": "user_prompt", "client_msg_id": "m", "text": text, "from": gone});
    keeps_its_json_form(
        &recorded,
        &EventBody::UserPrompt { client_msg_id: Some("m".into()), prompt: Prompt::new(text), from: from() },
    );

    let newer = [
        (json!({"happened": "reverted", "pull_request": 7, "by": "a"}), FollowNews::Unknown),
        (
            json!({"happened": "reached", "until": "deployed"}),
            FollowNews::Reached { until: FollowUntil::Unknown, pull_requests: Vec::new(), merged: vec![] },
        ),
        (
            json!({"happened": "prompt_dropped", "workspace": "w-lisbon", "session": "s-lisbon", "why": "expired"}),
            FollowNews::PromptDropped {
                chat_follow_id: None,
                workspace: "w-lisbon".into(),
                chat: Some("s-lisbon".into()),
                why: PromptDrop::Unknown,
            },
        ),
    ];
    for (news, reads_as) in newer {
        let newer = json!({"from": "follow", "follow": "f", "news": news});
        let recorded: EventBody =
            serde_json::from_value(json!({"type": "user_prompt", "client_msg_id": "m", "text": text, "from": newer}))
                .unwrap();

        let told = PromptFrom::Follow { follow: "f".into(), news: reads_as };
        let EventBody::UserPrompt { from, .. } = recorded else { panic!("a prompt") };
        assert_eq!(from, told, "{news} reads, recorded");
    }
}

/// As the hub records a prompt from another chat with the ID of the follow that started it.
#[test]
fn a_prompt_another_chat_sent_keeps_its_form() {
    let sent_by = json!({"from": "session", "session": "s-split"});
    let from = || PromptFrom::Chat { chat: "s-split".into() };
    let text = "Move the JSON parser";

    let recorded = json!({"type": "user_prompt", "client_msg_id": "start:f-1", "text": text, "from": sent_by});
    keeps_its_json_form(
        &recorded,
        &EventBody::UserPrompt { client_msg_id: Some("start:f-1".into()), prompt: Prompt::new(text), from: from() },
    );
}
