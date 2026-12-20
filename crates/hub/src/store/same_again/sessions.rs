use protocol::capability::Capabilities;
use protocol::capability::asking::QuestionAnswer;
use protocol::event::{ContentBlock, EventBody};
use protocol::fixtures;
use protocol::model::{DraftToKeep, Ending, QueuedPrompt, Rev, RunCapabilities, RunId, Seq, SessionStatus, SettledBy};
use protocol::prompt::{Prompt, PromptFrom};

use super::super::tests::{ask_question, notice};
use super::super::{Queued, StatusChange, Store, TurnEdge};
use super::rule::Said;

pub(super) fn session(store: &Store) -> Rev {
    store.get_session(&"s".into()).unwrap().session.rev
}

pub(super) fn replied(store: &Store) {
    let ends = StatusChange {
        status: SessionStatus::Idle,
        turn: TurnEdge::Ends(Some(protocol::event::TurnOutcome::Success)),
        background_tasks: None,
    };
    store.append(&"s".into(), None, &notice("prompt"), None, None, Some(SessionStatus::Running.into())).unwrap();
    store.append(&"s".into(), None, &notice("done"), None, None, Some(ends.into())).unwrap();
}

pub(super) fn read(store: &Store) -> Said {
    Said::Changed(store.mark_read(&"s".into(), Seq::new(u64::MAX)).unwrap().changed)
}

pub(super) fn replied_and_read(store: &Store) {
    replied(store);
    read(store);
}

pub(super) fn unread(store: &Store) -> Said {
    Said::Changed(store.mark_unread(&"s".into()).unwrap().changed)
}

pub(super) fn draft(store: &Store) -> Said {
    Said::Changed(store.set_draft(&"s".into(), &DraftToKeep::new("same"), None).unwrap().changed)
}

pub(super) fn drafted(store: &Store) {
    draft(store);
}

pub(super) fn no_draft(store: &Store) -> Said {
    Said::Changed(store.set_draft(&"s".into(), &DraftToKeep::default(), None).unwrap().changed)
}

pub(super) fn asked(store: &Store) {
    ask_question(store, "q");
}

pub(super) fn question(store: &Store) -> Rev {
    store.open_question(&"s".into(), &"q".into()).unwrap().rev
}

pub(super) fn answer_draft(store: &Store) -> Said {
    let answer = QuestionAnswer { typed: Some("On main".into()), picked: Vec::new() };
    Said::record(&store.draft_question(&"s".into(), &"q".into(), &[answer], 1).unwrap())
}

pub(super) fn answer_drafted(store: &Store) {
    asked(store);
    answer_draft(store);
}

pub(super) fn no_answer_draft(store: &Store) -> Said {
    Said::record(&store.draft_question(&"s".into(), &"q".into(), &[], 2).unwrap())
}

pub(super) fn queue(store: &Store) -> Said {
    let prompt = QueuedPrompt {
        intent: None,
        client_msg_id: "a".into(),
        prompt: Prompt::new("first"),
        from: PromptFrom::Person,
        compaction: None,
    };
    let Queued::Done(queuing) = store.queue_prompt(&"s".into(), &prompt).unwrap() else { panic!("refused") };
    Said::Changed(queuing.reading.changed)
}

pub(super) fn queued(store: &Store) {
    queue(store);
}

pub(super) fn unqueue(store: &Store) -> Said {
    Said::Changed(store.unqueue_prompt(&"s".into(), &"a".into()).unwrap().reading.changed)
}

/// Sets the claims of `s`, as a hub carrying on with a run puts them back, and again as the run's next launch finds
/// it running.
pub(super) fn claims(store: &Store) -> Said {
    let claims = RunCapabilities::new(RunId::new(1), Capabilities::default());
    Said::Changed(store.set_claims(&"s".into(), &claims).unwrap())
}

pub(super) fn subagent(store: &Store) -> Rev {
    store.get_subagent(&"s".into(), &"agent".into()).unwrap().unwrap().rev
}

fn recorded(store: &Store, body: &EventBody) -> Said {
    Said::Changed(!store.append(&"s".into(), None, body, None, None, None).unwrap().subagents.is_empty())
}

pub(super) fn started(store: &Store) {
    recorded(store, &fixtures::subagent_started("agent", false));
}

pub(super) fn model(store: &Store) -> Said {
    let reply = EventBody::Assistant {
        message_id: None,
        subagent: Some("agent".into()),
        model: Some("claude-haiku-5-5".into()),
        blocks: vec![ContentBlock::Thinking { text: "x".into() }],
        first_index: None,
    };
    recorded(store, &reply)
}

pub(super) fn holds(store: &Store) -> Said {
    recorded(store, &EventBody::SubagentContext { subagent: "agent".into(), tokens: 1_200 })
}

/// Keeps how a reply ended, as a device says it again after a lost reply.
pub(super) fn reply_heard(store: &Store) -> Said {
    Said::Changed(
        store.keep_reply_heard(&"s".into(), &"m".into(), Ending::ToTheEnd, SettledBy::Device).unwrap().is_some(),
    )
}

pub(super) fn reply_heard_rev(store: &Store) -> Rev {
    let heard = store.list_session_records(&"s".into()).unwrap().replies_heard;
    heard.first().expect("one reply heard").rev
}
