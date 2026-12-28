use protocol::attachment::{Attachment, MediaType};
use protocol::capability::settings::{Effort, Settings};
use protocol::model::{AttachmentId, ModelName, RunId, SessionId};
use protocol::prompt::{Prompt, PromptFrom};

use super::super::tests::{notice, store_with_session};
use super::super::{AddedBy, Schedule};
use super::*;
use crate::scheduling::{Submission, Timing};

fn effort(store: &Store) -> Effort {
    store.get_session(&"s".into()).unwrap().session.effort
}

fn at(effort: Effort) -> Settings {
    Settings { effort: Some(effort), ..Settings::default() }
}

#[test]
fn an_effort_is_kept_until_another_is_set() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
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
    let store = store_with_session(dir.path());
    let mode = || store.get_session(&"s".into()).unwrap().session.mode;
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
fn a_new_mode_moves_the_sessions_revision() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let before = store.get_session(&"s".into()).unwrap().session.rev;

    let planning = Settings { mode: Some(protocol::fixtures::plan_mode()), ..Settings::default() };
    store.configures(&"s".into(), &planning).unwrap();

    assert!(store.get_session(&"s".into()).unwrap().session.rev > before, "the feed has to announce it");
}

/// Setting options also sets the model, which the trigger names already, so this sets only the effort.
#[test]
fn a_new_effort_moves_the_sessions_revision() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let before = store.get_session(&"s".into()).unwrap().session.rev;

    lock(&store.writer).execute("UPDATE chat_execution SET effort = 'max' WHERE chat_id = 's'", []).unwrap();

    assert!(store.get_session(&"s".into()).unwrap().session.rev > before, "the feed has to announce it");
}

#[test]
fn a_level_a_newer_hub_wrote_keeps_its_id() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());

    lock(&store.writer).execute("UPDATE chat_execution SET effort = 'future' WHERE chat_id = 's'", []).unwrap();

    assert_eq!(effort(&store), Effort::parse("future").unwrap(), "the session retains the chosen ID");
}

#[test]
fn a_session_nothing_has_been_sent_in_is_deleted_with_a_new_revision() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let before = store.get_session(&"s".into()).unwrap().session;

    let (was, rev, _) = store.delete_unused_session(&"s".into()).unwrap().unwrap();

    assert_eq!(was, before, "it's given back as it was");
    assert!(rev > before.rev, "the feed has to announce it");
    assert!(matches!(store.get_session(&"s".into()), Err(StoreError::NotFound { .. })));
    assert!(matches!(store.delete_unused_session(&"s".into()), Err(StoreError::NotFound { .. })));
}

/// Files are added just before the prompt that carries them, so one no prompt carried is from a prompt that never
/// arrived.
#[test]
fn a_file_no_prompt_carried_goes_with_its_session() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let file =
        Attachment { id: AttachmentId::from("a"), name: "a.log".into(), media_type: MediaType::Text, size_bytes: 1 };
    store.add_attachment(&"s".into(), &file, AddedBy::Client).unwrap();

    assert!(store.delete_unused_session(&"s".into()).unwrap().is_some());

    assert_eq!(store.attachment(&"s".into(), &file.id).unwrap(), None);
}

fn kept_once(what: &str, send: impl Fn(&Store)) {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    send(&store);
    let before = store.get_session(&"s".into()).unwrap().session;

    assert!(store.delete_unused_session(&"s".into()).unwrap().is_none(), "{what}");

    assert_eq!(store.get_session(&"s".into()).unwrap().session, before, "{what} leaves it as it was");
}

#[test]
fn a_session_anything_has_been_sent_in_is_kept() {
    kept_once("an event", |store| {
        store.append(&"s".into(), None, &notice("x")).unwrap();
    });
    kept_once("a queued prompt", |store| {
        let later = Submission::new("m".into(), Prompt::new("later"), PromptFrom::Person, Timing::Later);
        store.submit_prompt(&mut Schedule::new("s".into()), &later).unwrap();
    });
}

#[test]
fn the_first_chat_check_on_the_writer_reuses_the_newest_suitable_open_chat() {
    use protocol::model::StartedBy;

    use super::super::Made;

    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let mut candidate = store.get_session(&"s".into()).unwrap();
    let workspace = candidate.session.workspace_id.clone();
    let person = |chat: &protocol::model::Session| chat.started_by.is_person();
    let earlier = store.open_session(&workspace, person).unwrap().unwrap();

    // Another client creates a chat while the caller is choosing settings.
    candidate.session.created_at_ms += 1;
    candidate.session.id = "t".into();
    store.insert_session(&candidate, None).unwrap();
    candidate.session.id = "u".into();
    candidate.session.closed_at_ms = Some(candidate.session.created_at_ms);
    store.insert_session(&candidate, None).unwrap();
    candidate.session.id = "v".into();
    candidate.session.closed_at_ms = None;
    candidate.session.started_by = StartedBy::Session { session_id: earlier.id, call: None };
    store.insert_session(&candidate, None).unwrap();

    let latest = store.open_session(&workspace, |_| true).unwrap().unwrap();
    assert_eq!(latest.id.as_str(), "v");
    let Some(Made::Earlier(found)) = store.ensure_session(&candidate, person).unwrap() else { panic!() };
    assert_eq!(found.id.as_str(), "t");
}

#[test]
fn a_first_chat_cannot_be_inserted_after_archiving_has_started() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let chat = store.get_session(&"s".into()).unwrap();
    let workspace = &chat.session.workspace_id;
    store.delete_unused_session(&chat.session.id).unwrap().unwrap();
    store.start_move(workspace, crate::store::Move::Archive).unwrap().unwrap();

    let made = store.ensure_session(&chat, |_| true).unwrap();

    assert!(made.is_none());
    assert!(store.list_sessions(workspace).unwrap().is_empty());
}

#[test]
fn making_a_chat_is_when_the_person_last_did_something_in_its_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let before = store.get_workspace(&"w".into()).unwrap();
    let mut chat = super::super::tests::idle_session(before.created_at_ms + 50);
    chat.session.id = "t".into();

    store.insert_session(&chat, None).unwrap();

    let after = store.get_workspace(&"w".into()).unwrap();
    assert_eq!(after.user_active_at_ms, Some(before.created_at_ms + 50));
    assert!(after.rev > before.rev, "a client only takes a newer copy");
}

#[test]
fn a_runs_claims_leave_the_record_with_its_exit() {
    use protocol::event::{EventBody, ExitReason};

    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let id = SessionId::from("s");
    let run = || store.get_session(&id).unwrap().session.agent_capabilities.map(|claimed| claimed.run);
    let exited =
        EventBody::AgentExited { reason: ExitReason::WorkerLost, code: None, signal: None, stderr_tail: vec![] };
    store.meets_its_worker("s");
    assert_eq!(run(), Some(RunId::new(1)));

    store.append(&id, Some(RunId::new(2)), &exited).unwrap();
    assert_eq!(run(), Some(RunId::new(1)), "another run's exit leaves them");
    store.append(&id, Some(RunId::new(1)), &exited).unwrap();
    assert_eq!(run(), None);
}
