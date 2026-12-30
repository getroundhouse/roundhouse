use protocol::attachment::{Attachment, MAX_PER_PROMPT, MediaType};
use protocol::event::EventBody;
use protocol::model::{AttachmentId, Draft, DraftToKeep, StoppedBy};
use protocol::prompt::{Prompt, PromptFrom};

use super::id;
use crate::scheduling::{Refusal, ScheduleControl, Submission, Timing};
use crate::store::tests::store_with_chat;
use crate::store::{AddedBy, Schedule, StoreError};

fn log_file(id: &str, name: &str) -> Attachment {
    Attachment { id: AttachmentId::from(id), name: name.to_string(), media_type: MediaType::Text, size_bytes: 3 }
}

fn with_files(files: &[Attachment]) -> DraftToKeep {
    DraftToKeep {
        text: "see these".to_string(),
        files: files.iter().map(|file| file.id.clone()).collect(),
        ..Default::default()
    }
}

#[test]
fn a_drafts_files_are_named_as_the_chat_has_them_and_one_it_hasnt_been_given_is_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    store.add_attachment(&id(), &log_file("a1", "build.log"), AddedBy::Client).unwrap();

    let (kept, changed) =
        store.set_draft(&id(), &with_files(&[log_file("a1", "build.log"), log_file("a2", "never.log")]), None).unwrap();

    assert!(changed);
    assert_eq!(kept.draft.files, [log_file("a1", "build.log")]);
    assert_eq!(store.draft(&id()), kept.draft);
}

#[test]
fn a_file_nothing_will_send_is_let_go_of() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    store.add_attachment(&id(), &log_file("a1", "build.log"), AddedBy::Client).unwrap();

    assert!(store.let_go_of_attachment(&id(), &"a1".into()).unwrap());

    assert_eq!(store.attachment(&id(), &"a1".into()).unwrap(), None);
    assert!(!store.let_go_of_attachment(&id(), &"a1".into()).unwrap(), "letting go again does nothing more");
}

#[test]
fn a_draft_names_no_more_files_than_a_prompt_can_carry() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let files: Vec<Attachment> = (0..=MAX_PER_PROMPT).map(|n| log_file(&format!("a{n}"), "build.log")).collect();
    for file in &files {
        store.add_attachment(&id(), file, AddedBy::Client).unwrap();
    }

    let (kept, changed) = store.set_draft(&id(), &with_files(&files), None).unwrap();

    assert!(changed);
    assert_eq!(kept.draft.files, files[..MAX_PER_PROMPT]);
    assert_eq!(store.draft(&id()), kept.draft);
}

fn add_files(store: &crate::store::Store, ids: &[&str]) {
    for file in ids {
        store.add_attachment(&id(), &log_file(file, "build.log"), AddedBy::Client).unwrap();
    }
}

fn prompt_carrying(file: &str) -> EventBody {
    EventBody::UserPrompt {
        client_msg_id: None,
        prompt: Prompt::carrying("see this", vec![log_file(file, "build.log")]),
        from: PromptFrom::Person,
    }
}

#[test]
fn a_file_the_draft_or_a_sent_prompt_names_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    add_files(&store, &["drafted", "sent", "placed"]);
    store.set_draft(&id(), &with_files(&[log_file("drafted", "build.log")]), None).unwrap();
    store.append(&id(), None, &prompt_carrying("sent")).unwrap();
    store.set_attachment_placed_at(&id(), &"placed".into(), ".context/attachments/build.log").unwrap();

    let let_go = ["drafted", "sent", "placed"].map(|file| store.let_go_of_attachment(&id(), &file.into()).unwrap());

    assert_eq!(let_go, [false; 3]);
    assert!(store.attachment(&id(), &"sent".into()).unwrap().is_some());
}

#[test]
fn an_image_from_the_agent_is_never_let_go_of() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let screenshot = Attachment { media_type: MediaType::Png, ..log_file("shot", "screenshot.png") };
    store.add_attachment(&id(), &screenshot, AddedBy::Agent).unwrap();

    assert!(!store.let_go_of_attachment(&id(), &"shot".into()).unwrap(), "only a client's file can be in a draft");
    assert!(store.attachment(&id(), &"shot".into()).unwrap().is_some());
}

#[test]
fn closing_a_chat_takes_its_draft_and_lets_go_of_the_files_only_the_draft_named() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    add_files(&store, &["drafted", "sent", "queued"]);
    let files = ["drafted", "sent", "queued"].map(|file| log_file(file, "build.log"));
    store.set_draft(&id(), &with_files(&files), None).unwrap();
    store.append(&id(), None, &prompt_carrying("sent")).unwrap();
    let prompt = Prompt::carrying("check this", vec!["queued".into()]);
    store.sends("s", &Submission::new("q".into(), prompt, PromptFrom::Person, Timing::Later));

    let woken = store.watches("s");
    let closed = store.closes("s", true);
    woken();

    assert_eq!(closed.told.files.chats, [(id(), vec!["drafted".into()])]);
    let kept = ["drafted", "sent", "queued"].map(|file| store.attachment(&id(), &file.into()).unwrap().is_some());
    assert_eq!(kept, [false, true, true]);
    let (_, typed_late) = store.set_draft(&id(), &DraftToKeep::new("typed as it closed"), None).unwrap();
    assert!(!typed_late, "a closed chat keeps none");
    store.closes("s", false);
    assert_eq!(store.draft(&id()), Draft::default(), "none comes back as it opens again");
}

#[test]
fn a_scheduled_prompt_that_lost_a_file_before_submission_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    store.stop_chat(&mut Schedule::new(id()), StoppedBy::Person, false).unwrap();
    let file = log_file("gone", "build.log");
    store.add_attachment(&id(), &file, AddedBy::Client).unwrap();
    assert!(store.let_go_of_attachment(&id(), &file.id).unwrap());

    for timing in [Timing::Now, Timing::Later] {
        let prompt = Prompt::carrying("check this", vec![file.id.clone()]);
        let submission = Submission::new("q".into(), prompt, PromptFrom::Person, timing);
        let refused = store.submit_prompt(&mut Schedule::new(id()), &submission);
        assert!(matches!(refused, Err(StoreError::Refused(Refusal::MissingFile))), "{refused:?}");
        assert_eq!(store.scheduled_prompt(&id(), &submission.id), None);
        assert_eq!(store.submitted(&id(), &submission.id).unwrap(), None);
        assert_eq!(store.saved_schedule(&id()).unwrap().control, ScheduleControl::Stopped);
    }
}
