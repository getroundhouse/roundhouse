use protocol::attachment::{Attachment, MediaType};
use protocol::capability::settings::{Effort, Settings};
use protocol::model::{AttachmentId, ChatId, ModelName, RunId, WorkspaceId};
use protocol::prompt::{Prompt, PromptFrom};

use super::super::tests::{new_chat, notice, store_with_chat};
use super::super::{AddedBy, Schedule, Store, StoreError, lock};
use super::*;
use crate::scheduling::{Submission, Timing};

fn effort(store: &Store) -> Effort {
    store.chat_selection(&"s".into()).unwrap().effort
}

fn at(effort: Effort) -> Settings {
    Settings { effort: Some(effort), ..Settings::default() }
}

#[test]
fn an_effort_is_kept_until_another_is_set() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    assert_eq!(effort(&store), Effort::Xhigh);

    store.configures(&"s".into(), &at(Effort::Medium)).unwrap();
    assert_eq!(effort(&store), Effort::Medium);

    let others = Settings {
        model: Some(ModelName::named("haiku")),
        mode: Some(protocol::fixtures::plan_mode()),
        ..Settings::default()
    };
    store.configures(&"s".into(), &others).unwrap();
    assert_eq!(effort(&store), Effort::Medium, "changing the others leaves it");

    store.configures(&"s".into(), &at(Effort::Low)).unwrap();
    assert_eq!(effort(&store), Effort::Low);
}

#[test]
fn a_mode_is_kept_until_another_is_set() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let mode = || store.saved_schedule(&"s".into()).unwrap().mode;
    assert_eq!(mode(), protocol::fixtures::full_access());

    for chosen in [protocol::fixtures::plan_mode(), protocol::fixtures::full_access()] {
        let change = Settings { mode: Some(chosen), ..Settings::default() };
        store.configures(&"s".into(), &change).unwrap();
        assert_eq!(mode(), chosen);
    }
    store.configures(&"s".into(), &at(Effort::Low)).unwrap();
    assert_eq!(mode(), protocol::fixtures::full_access(), "changing the others leaves it");
}

#[test]
fn a_new_mode_moves_the_chats_revision() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let before = store.chat(&"s".into()).unwrap().rev;

    let planning = Settings { mode: Some(protocol::fixtures::plan_mode()), ..Settings::default() };
    store.configures(&"s".into(), &planning).unwrap();

    assert!(store.chat(&"s".into()).unwrap().rev > before, "the feed has to announce it");
}

/// Setting options also sets the model, which the trigger names already, so this sets only the effort.
#[test]
fn a_new_effort_moves_the_chats_revision() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let before = store.chat(&"s".into()).unwrap().rev;

    lock(&store.writer).execute("UPDATE chat_execution SET effort = 'max' WHERE chat_id = 's'", []).unwrap();

    assert!(store.chat(&"s".into()).unwrap().rev > before, "the feed has to announce it");
}

#[test]
fn a_level_a_newer_hub_wrote_keeps_its_id() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());

    lock(&store.writer).execute("UPDATE chat_execution SET effort = 'future' WHERE chat_id = 's'", []).unwrap();

    assert_eq!(effort(&store), Effort::parse("future").unwrap(), "the chat retains the chosen ID");
}

#[test]
fn a_chat_nothing_has_been_sent_in_is_deleted_with_a_new_revision() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let before = store.chat(&"s".into()).unwrap();

    let (was, rev, _) = store.delete_unused_chat(&"s".into()).unwrap().unwrap();

    assert_eq!(was, before, "it's given back as it was");
    assert!(rev > before.rev, "the feed has to announce it");
    assert!(matches!(store.chat(&"s".into()), Err(StoreError::NotFound { .. })));
    assert!(matches!(store.delete_unused_chat(&"s".into()), Err(StoreError::NotFound { .. })));
}

/// Files are added just before the prompt that carries them, so one no prompt carried is from a prompt that never
/// arrived.
#[test]
fn a_file_no_prompt_carried_goes_with_its_chat() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let file =
        Attachment { id: AttachmentId::from("a"), name: "a.log".into(), media_type: MediaType::Text, size_bytes: 1 };
    store.add_attachment(&"s".into(), &file, AddedBy::Client).unwrap();

    assert!(store.delete_unused_chat(&"s".into()).unwrap().is_some());

    assert_eq!(store.attachment(&"s".into(), &file.id).unwrap(), None);
}

fn kept_once(what: &str, send: impl Fn(&Store)) {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    send(&store);
    let before = store.chat(&"s".into()).unwrap();

    assert!(store.delete_unused_chat(&"s".into()).unwrap().is_none(), "{what}");

    assert_eq!(store.chat(&"s".into()).unwrap(), before, "{what} leaves it as it was");
}

#[test]
fn a_chat_anything_has_been_sent_in_is_kept() {
    kept_once("an event", |store| {
        store.append(&"s".into(), None, &notice("x")).unwrap();
    });
    kept_once("a queued prompt", |store| {
        let later = Submission::new("m".into(), Prompt::new("later"), PromptFrom::Person, Timing::Later);
        store.submit_prompt(&mut Schedule::new("s".into()), &later).unwrap();
    });
}

#[test]
fn closing_between_prompt_validation_and_submission_cannot_lose_an_admitted_prompt() {
    for close_first in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_chat(dir.path());
        let id = ChatId::from("s");
        let mut schedule = Schedule::new(id.clone());
        schedule.read(&store).unwrap();
        let request = hub_scheduling::testing::submission("send", Timing::Now);

        if close_first {
            store.delete_unused_chat(&id).unwrap().unwrap();
            let sent = store.submit_prompt(&mut schedule, &request);
            assert!(matches!(sent, Err(StoreError::NotFound { .. })));
            assert!(store.submitted(&id, &request.id).unwrap().is_none());
        } else {
            let sent = store.submit_prompt(&mut schedule, &request).unwrap();
            assert!(store.delete_unused_chat(&id).unwrap().is_none());
            store.change_closed(&mut schedule, true, false).unwrap();
            assert!(!store.chat(&id).unwrap().is_open());
            assert_eq!(store.submitted(&id, &request.id).unwrap().unwrap().at, sent.at);
        }
    }
}

#[test]
fn repeating_a_close_or_reopen_does_not_move_the_chat_revision_or_the_close_time() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = store_with_chat(dir.path());
    let clock = crate::clock::Clock::fixed(1);
    store.clock = clock.clone();
    let mut schedule = Schedule::new("s".into());
    store.append(&schedule.id, None, &notice("used")).unwrap();

    for close in [true, false] {
        store.change_closed(&mut schedule, close, false).unwrap();
        let before = store.chat(&schedule.id).unwrap();
        clock.advance(1);
        store.change_closed(&mut schedule, close, false).unwrap();
        assert_eq!(store.chat(&schedule.id).unwrap(), before);
    }
}

#[test]
fn the_first_chat_check_on_the_writer_reuses_the_newest_suitable_open_chat() {
    use protocol::model::StartedBy;

    use super::super::Made;

    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let mut candidate = new_chat("t", "w");
    let person = |chat: &Chat| chat.started_by.is_person();
    let earlier = store.open_chat(&candidate.workspace, person).unwrap().unwrap();
    store.create_chat(&candidate, Creation::Seed).unwrap().unwrap();
    candidate.id = "u".into();
    store.create_chat(&candidate, Creation::Seed).unwrap().unwrap();
    store.change_closed(&mut Schedule::new(candidate.id.clone()), true, false).unwrap();
    candidate.id = "v".into();
    candidate.by = StartedBy::Chat { chat_id: earlier.id, call: None };
    store.create_chat(&candidate, Creation::Seed).unwrap().unwrap();
    let latest = store.open_chat(&candidate.workspace, |_| true).unwrap().unwrap();
    assert_eq!(latest.id.as_str(), "v");
    let Some(Made::Earlier(found)) = store.create_chat(&candidate, Creation::FirstOpen(person)).unwrap() else {
        panic!()
    };
    assert_eq!(found.as_str(), "t");
}

#[test]
fn a_first_chat_cannot_be_inserted_after_archiving_has_started() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let chat = new_chat("new", "w");
    store.delete_unused_chat(&"s".into()).unwrap().unwrap();
    store.start_move(&chat.workspace, crate::store::Move::Archive).unwrap().unwrap();
    let made = store.create_chat(&chat, Creation::FirstOpen(|_| true)).unwrap();
    assert!(made.is_none());
    let explicit = store.create_chat(&chat, Creation::Requested(&"request".into())).unwrap();
    assert!(explicit.is_none());
    assert!(store.chats(&chat.workspace).unwrap().is_empty());
}

#[test]
fn making_a_chat_is_when_the_person_last_did_something_in_its_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let before = store.get_workspace(&"w".into()).unwrap();
    let chat = new_chat("t", "w");
    let Some(super::super::Made::New(made)) = store.create_chat(&chat, Creation::Requested(&"request".into())).unwrap()
    else {
        panic!()
    };
    let after = store.get_workspace(&"w".into()).unwrap();
    assert_eq!(after.user_active_at_ms, Some(store.chat(&made).unwrap().created_at_ms));
    assert!(after.rev > before.rev, "a client only takes a newer copy");
}

#[test]
fn creating_and_retrying_an_empty_chat_leaves_no_work() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let chat = new_chat("new", "w");
    let request = "create".into();
    for _ in 0..2 {
        store.create_chat(&chat, Creation::Requested(&request)).unwrap().unwrap();
    }
    assert!(store.chat(&chat.id).unwrap().is_open());
    assert!(!store.unfinished_chats(None).unwrap().contains(&chat.id));
    assert!(!store.chats_to_stop(&chat.workspace).unwrap().contains(&chat.id));
    assert!(!store.chats_with_execution(&chat.workspace).unwrap().contains(&chat.id));
    assert!(store.delete_unused_chat(&chat.id).unwrap().is_some());
}

#[test]
fn a_retry_at_the_writer_after_deletion_remembers_the_creation_without_repeating_it() {
    use super::super::Made;
    use crate::store::operations::{Operation, for_operation};

    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let chat = new_chat("original", "w");
    let request = "create".into();
    let create = |input| {
        let operation = Operation::new([1; 32], input);
        for_operation(Some(operation), || store.create_chat(&chat, Creation::Requested(&request)))
    };
    assert_eq!(create([2; 32]).unwrap(), Some(Made::New(chat.id.clone())));
    store.delete_unused_chat(&chat.id).unwrap().unwrap();

    assert_eq!(create([2; 32]).unwrap(), Some(Made::Earlier(chat.id.clone())));
    assert!(matches!(create([3; 32]), Err(StoreError::RequestConflict)));
    assert!(matches!(store.chat(&chat.id), Err(StoreError::NotFound { .. })));
}

#[test]
fn removing_a_message_keeps_its_receipt_but_no_longer_reports_it_as_queued() {
    use crate::store::scheduling::MessageDelivery;

    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let mut schedule = Schedule::new("s".into());
    let prompt = hub_scheduling::testing::submission("p", Timing::Later);
    store.submit_prompt(&mut schedule, &prompt).unwrap();
    assert_eq!(store.message_delivery(&schedule.id, &prompt.id).unwrap(), MessageDelivery::Queued);
    store.withdraw_prompt(&mut schedule, &prompt.id, &PromptFrom::Person).unwrap();
    assert!(store.submit_prompt(&mut schedule, &prompt).unwrap().again);
    assert_eq!(store.message_delivery(&schedule.id, &prompt.id).unwrap(), MessageDelivery::Removed);
    assert!(store.queued(&schedule.id).unwrap().is_empty());
}

#[test]
fn a_queued_prompt_waits_without_counting_as_work_until_sent() {
    use crate::store::scheduling::{MessageDelivery, Phase};

    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let id = ChatId::from("s");
    let workspace = WorkspaceId::from("w");
    let account = protocol::model::AccountId::from("a");
    lock(&store.writer)
        .execute("UPDATE chat_execution SET account_source='hub',account_id='a' WHERE chat_id='s'", [])
        .unwrap();
    let counts = || store.at_work_on_accounts().unwrap();
    let activity = || {
        let (chat, work) = store.chat_activities(&workspace).unwrap().pop().unwrap();
        assert_eq!(chat.id, id);
        (work.phase, work.queued)
    };
    assert_eq!(activity(), (Phase::Idle, 0));
    assert!(counts().is_empty());
    let prompt = hub_scheduling::testing::submission("p", Timing::Later);
    store.sends("s", &prompt);
    assert_eq!(activity(), (Phase::Idle, 1));
    assert!(counts().is_empty());
    assert_eq!(store.chats_to_stop(&workspace).unwrap(), std::slice::from_ref(&id));
    store.send_prompt_now(&mut Schedule::new(id.clone()), &prompt.id).unwrap();
    assert!(matches!(store.message_delivery(&id, &prompt.id).unwrap(), MessageDelivery::Sent(_)));
    assert_eq!(activity(), (Phase::Running, 0));
    assert_eq!(counts().get(&account), Some(&1));
    let diagnostic = store.diagnostic_chat(id.clone()).unwrap();
    assert_eq!(diagnostic.activity.phase, Phase::Running);
    assert_eq!(diagnostic.last_seq, store.submitted(&id, &prompt.id).unwrap().unwrap().at.unwrap());
    store.stops("s");
    assert_eq!(activity(), (Phase::Idle, 0));
    assert!(counts().is_empty());
}

#[test]
fn an_autonomous_turn_waiting_for_approval_still_counts_on_its_account() {
    use protocol::worker::executions::{Foreground, WorkerEvent};

    use crate::store::scheduling::Phase;
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    lock(&store.writer)
        .execute("UPDATE chat_execution SET account_source='hub',account_id='a' WHERE chat_id='s'", [])
        .unwrap();
    let mut execution = hub_scheduling::testing::running();
    execution.foreground = Foreground::WaitingApproval { turn: 1 };
    store.hears("s", WorkerEvent::ExecutionChanged(Box::new(execution)));
    let id = ChatId::from("s");
    let target = store.prompt_target(&id).unwrap();
    assert_eq!(target.workspace, WorkspaceId::from("w"));
    assert_eq!((target.current, target.mode), store.chat_settings(&id).unwrap());
    assert_eq!(target.run.unwrap().id, RunId::new(1));
    assert_eq!(store.chat_login(&id).unwrap().1, ChatLogin::Hub("a".into()));
    assert_eq!(store.activity(&id).unwrap().phase, Phase::WaitingApproval);
    assert_eq!(store.at_work_on_accounts().unwrap().get(&"a".into()), Some(&1));
    store.closes("s", true);
    assert!(store.at_work_on_accounts().unwrap().is_empty());
}
