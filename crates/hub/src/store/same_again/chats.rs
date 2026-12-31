use protocol::capability::asking::QuestionAnswer;
use protocol::event::{ContentBlock, EventBody, TurnOutcome};
use protocol::fixtures;
use protocol::model::{DraftToKeep, Ending, Rev, Seq, SettledBy};
use protocol::prompt::{Prompt, PromptFrom};

use super::super::follows::scripted::turn_ended;
use super::super::tests::ask_question;
use super::super::{Schedule, Store};
use super::rule::Said;
use crate::scheduling::{Disposition, Submission, Timing};

pub(super) fn chat(store: &Store) -> Rev {
    store.chat(&"s".into()).unwrap().rev
}

pub(super) fn replied(store: &Store) {
    store.hears("s", turn_ended(TurnOutcome::Success));
}

pub(super) fn read(store: &Store) -> Said {
    Said::Changed(store.mark_read(&"s".into(), Seq::new(u64::MAX)).unwrap())
}

pub(super) fn replied_and_read(store: &Store) {
    replied(store);
    read(store);
}

pub(super) fn unread(store: &Store) -> Said {
    Said::Changed(store.mark_unread(&"s".into()).unwrap())
}

pub(super) fn draft(store: &Store) -> Said {
    Said::Changed(store.set_draft(&"s".into(), &DraftToKeep::new("same"), None).unwrap().1)
}

pub(super) fn drafted(store: &Store) {
    draft(store);
}

pub(super) fn no_draft(store: &Store) -> Said {
    Said::Changed(store.set_draft(&"s".into(), &DraftToKeep::default(), None).unwrap().1)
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
    let prompt = Submission::new("a".into(), Prompt::new("first"), PromptFrom::Person, Timing::Later);
    Said::Changed(!store.submit_prompt(&mut Schedule::new("s".into()), &prompt).unwrap().again)
}

#[test]
fn withdrawing_twice_leaves_the_schedule_and_revisions_as_the_first_withdrawal_left_them() {
    let dir = tempfile::tempdir().unwrap();
    let store = super::super::tests::store_with_chat(dir.path());
    let id = "s".into();
    let prompt = "a".into();
    queue(&store);
    let record = || store.scheduled_prompt(&id, &prompt).unwrap();
    assert_eq!(record().disposition, Disposition::Queued);
    let withdraw = || store.withdraw_prompt(&mut Schedule::new(id.clone()), &prompt, &PromptFrom::Person).unwrap();
    withdraw();
    assert!(store.queued(&id).unwrap().is_empty());
    let state = || (store.saved_schedule(&id).unwrap(), record(), chat(&store), store.current_rev().unwrap());
    let withdrawn = state();
    withdraw();
    assert_eq!(state(), withdrawn);
}

pub(super) fn subagent(store: &Store) -> Rev {
    store.get_subagent(&"s".into(), &"agent".into()).unwrap().unwrap().rev
}

fn recorded(store: &Store, body: &EventBody) -> Said {
    Said::Changed(!store.append(&"s".into(), None, body).unwrap().subagents.is_empty())
}

pub(super) fn started(store: &Store) {
    recorded(store, &fixtures::subagent_started("agent", false));
}

pub(super) fn model(store: &Store) -> Said {
    let reply = EventBody::Assistant {
        message_id: None,
        subagent: Some("agent".into()),
        model: Some("claude-haiku-5-5".into()),
        blocks: vec![ContentBlock::Thinking { form: None, text: "x".into() }],
        first_index: None,
    };
    recorded(store, &reply)
}

pub(super) fn holds(store: &Store) -> Said {
    recorded(store, &EventBody::SubagentContext { subagent: "agent".into(), tokens: 1_200 })
}

/// Keeps how a reply ended, as a device does when it reports that again.
pub(super) fn reply_heard(store: &Store) -> Said {
    Said::Changed(
        store.keep_reply_heard(&"s".into(), &"m".into(), Ending::ToTheEnd, SettledBy::Device).unwrap().is_some(),
    )
}

pub(super) fn reply_heard_rev(store: &Store) -> Rev {
    let heard = store.list_related_records(&"s".into()).unwrap().replies_heard;
    heard.first().expect("one reply heard").rev
}
