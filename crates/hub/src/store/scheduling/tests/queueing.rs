//! What a prompt still in the queue allows, and what's left of one that's gone.

use hub_scheduling::Refusal;
use protocol::attachment::{Attachment, MediaType};
use protocol::capability::settings::Settings;
use protocol::event::EventBody;
use protocol::model::{AgentAccount, FollowId, ModelName, Seq, SessionId};
use protocol::prompt::{ModelSelection, PromptFrom};

use super::super::super::operations::{Operation, Previous, Saved, for_operation};
use super::super::super::tests::{another_workspace, store_with_session};
use super::super::super::{AddedBy, Store, StoreError, lock};
use super::super::{Schedule, Submitted};
use crate::scheduling::{Disposition, Ending, PromptRecord, Submission, Timing};

struct Chat {
    store: Store,
    schedule: Schedule,
    _dir: tempfile::TempDir,
}

impl Chat {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        Self { store: store_with_session(dir.path()), schedule: Schedule::new(id()), _dir: dir }
    }

    fn submit(&mut self, submission: &Submission) -> Result<Submitted, StoreError> {
        self.store.submit_prompt(&mut self.schedule, submission)
    }

    fn queue(&mut self, prompt: &str) {
        self.submit(&later(prompt)).unwrap();
    }

    /// With a file the chat has.
    fn queue_with_file(&mut self, prompt: &str, from: PromptFrom) -> Attachment {
        let file = self.store.add_attachment(&id(), &log_file(prompt), AddedBy::Client).unwrap();
        let mut submission = Submission { from, ..later(prompt) };
        submission.prompt.files = vec![file.id.clone()];
        self.submit(&submission).unwrap();
        file
    }

    fn edit(&mut self, prompt: &str, text: &str, editor: PromptFrom) -> Result<(), StoreError> {
        self.store.edit_prompt(&mut self.schedule, &prompt.into(), text.into(), editor, |_, _| None)
    }

    fn remove(&mut self, prompt: &str, by: &PromptFrom) -> Result<(), StoreError> {
        self.store.withdraw_prompt(&mut self.schedule, &prompt.into(), by)
    }

    fn send_now(&mut self, prompt: &str) -> Result<(), StoreError> {
        self.store.send_prompt_now(&mut self.schedule, &prompt.into())
    }

    /// As a hub that starts again reads it, once it's the same as what the chat's task has in memory.
    fn waiting(&mut self) -> Vec<PromptRecord> {
        let saved = self.store.saved_session(&id()).unwrap().queue;
        assert_eq!(self.schedule.read(&self.store).unwrap().queue, saved);
        saved
    }

    fn texts(&mut self) -> Vec<String> {
        self.waiting().into_iter().map(|prompt| prompt.prompt.text).collect()
    }

    fn has(&self, file: &Attachment) -> bool {
        self.store.attachment(&id(), &file.id).unwrap().is_some()
    }
}

fn id() -> SessionId {
    "s".into()
}

fn later(prompt: &str) -> Submission {
    hub_scheduling::testing::submission(prompt, Timing::Later)
}

fn agent() -> PromptFrom {
    PromptFrom::Session { session: "other".into() }
}

fn log_file(name: &str) -> Attachment {
    Attachment { id: name.into(), name: format!("{name}.log"), media_type: MediaType::Text, size_bytes: 3 }
}

fn refused<T: std::fmt::Debug>(result: Result<T, StoreError>) -> Refusal {
    match result {
        Err(StoreError::Refused(refusal)) => refusal,
        other => panic!("not refused: {other:?}"),
    }
}

#[test]
fn an_edit_keeps_the_prompts_place_files_and_settings_from_when_it_was_queued() {
    let mut chat = Chat::new();
    let file = chat.queue_with_file("a", PromptFrom::Person);
    let selection = ModelSelection::execution(&chat.store.get_session(&id()).unwrap().session);
    let another = Settings { model: Some(ModelName::named("another-model")), ..Settings::default() };
    chat.store.configures(&id(), &another).unwrap();
    chat.queue("b");

    chat.edit("a", "changed", PromptFrom::Person).unwrap();
    assert!(chat.submit(&later("a")).unwrap().again);
    assert_eq!(chat.texts(), ["changed", "do b"]);
    chat.edit("a", " ", PromptFrom::Person).unwrap();
    assert_eq!(refused(chat.edit("b", " ", PromptFrom::Person)), Refusal::Empty);

    assert_eq!(chat.texts(), [" ", "do b"], "a file can go by itself");
    let [a, b] = &chat.waiting()[..] else { panic!("both wait") };
    assert_eq!(a.prompt.files, [file]);
    assert_eq!(a.prompt.selection.as_deref(), Some(&selection));
    assert_ne!(b.prompt.selection.as_deref(), Some(&selection));
}

#[test]
fn a_removed_prompt_cant_come_back_and_leaves_none_of_its_text() {
    let mut chat = Chat::new();
    chat.queue("a");
    chat.queue("b");

    for _ in 0..2 {
        chat.remove("a", &PromptFrom::Person).unwrap();
    }

    assert_eq!(refused(chat.edit("a", "too late", PromptFrom::Person)), Refusal::Missing);
    assert_eq!(refused(chat.send_now("a")), Refusal::Missing);
    assert_eq!(chat.submit(&later("a")).unwrap(), Submitted { at: None, again: true });
    assert_eq!(chat.texts(), ["do b"]);
    let removed = chat.store.scheduled_prompt(&id(), &"a".into()).unwrap();
    assert_eq!((removed.disposition, removed.prompt.text.as_str()), (Disposition::Ended { how: Ending::Removed }, ""));
}

#[test]
fn a_prompt_already_sent_cant_be_changed_removed_or_sent_twice() {
    let mut chat = Chat::new();
    chat.queue("a");
    chat.send_now("a").unwrap();
    let sent = chat.waiting();

    assert_eq!(refused(chat.edit("a", "too late", PromptFrom::Person)), Refusal::AlreadySent);
    assert_eq!(refused(chat.remove("a", &PromptFrom::Person)), Refusal::AlreadySent);
    chat.send_now("a").unwrap();

    assert_eq!(chat.waiting(), sent);
    assert_eq!(chat.store.read_events(&id(), Seq::new(1), 10, u64::MAX, false).unwrap().len(), 1);
}

#[test]
fn removing_a_prompt_lets_go_of_only_the_files_another_chat_brought() {
    for (writer, editor, kept) in [(PromptFrom::Person, agent(), true), (agent(), PromptFrom::Person, false)] {
        let mut chat = Chat::new();
        let file = chat.queue_with_file("a", writer);
        chat.edit("a", "edited", editor.clone()).unwrap();
        assert_eq!(chat.waiting()[0].from, editor);

        chat.remove("a", &PromptFrom::Person).unwrap();

        assert_eq!(chat.has(&file), kept);
    }
}

#[test]
fn once_a_chat_closes_only_the_person_can_change_its_queue() {
    let mut chat = Chat::new();
    chat.queue("a");
    chat.queue("b");
    chat.store.change_closed(&mut chat.schedule, true, false).unwrap();

    assert!(matches!(chat.edit("a", "changed", agent()), Err(StoreError::Refused(Refusal::ChatClosed))));
    assert!(matches!(chat.remove("a", &agent()), Err(StoreError::Refused(Refusal::ChatClosed))));
    assert!(matches!(chat.send_now("a"), Err(StoreError::Refused(Refusal::ChatClosed))));
    assert_eq!(chat.texts(), ["do a", "do b"]);

    chat.edit("a", "changed", PromptFrom::Person).unwrap();
    chat.remove("b", &PromptFrom::Person).unwrap();
    assert_eq!(chat.texts(), ["changed"]);
}

#[test]
fn a_person_is_active_when_they_queue_a_prompt_but_not_when_it_goes_or_another_chat_sends_one() {
    let mut chat = Chat::new();
    let forget = "UPDATE chats SET user_active_at_ms = 1; UPDATE workspaces SET user_active_at_ms = 1";
    let forget = |chat: &Chat| lock(&chat.store.writer).execute_batch(forget).unwrap();
    let active = |chat: &Chat| {
        let session = chat.store.get_session(&id()).unwrap().session.user_active_at_ms;
        (session, chat.store.get_workspace(&"w".into()).unwrap().user_active_at_ms)
    };

    let under = AgentAccount { id: Some("claude-0123456789abcdef".into()), logged_in: true, ..AgentAccount::default() };
    chat.store.launched_under(&id(), &under).unwrap();
    forget(&chat);
    chat.queue("a");
    let (session, workspace) = active(&chat);
    let used = chat.schedule.take_committed().unwrap().account.unwrap().used_at_ms;
    assert_eq!(used, session, "so does the account it's on");
    assert!(session > Some(1), "{session:?}");
    assert_eq!(workspace, session);

    forget(&chat);
    chat.send_now("a").unwrap();
    chat.submit(&Submission { from: agent(), ..later("b") }).unwrap();
    chat.queue("a");
    assert_eq!(active(&chat), (Some(1), Some(1)));
}

#[test]
fn a_message_brings_its_files_and_follow_in_one_commit_with_its_receipt() {
    let mut chat = Chat::new();
    another_workspace(&chat.store, "elsewhere");
    let mut sender = super::super::super::tests::idle_session(1);
    (sender.session.id, sender.session.workspace_id) = ("other".into(), "elsewhere".into());
    chat.store.insert_session(&sender, None).unwrap();
    let file = log_file("report");
    let mut message = Submission { from: agent(), timing: Timing::Now, ..later("message") };
    message.prompt.files = vec![file.id.clone()];
    let follower = SessionId::from("other");
    let mut receive = |key: u8| {
        let operation = Operation::new([key; 32], [0; 32]);
        let Chat { store, schedule, .. } = &mut chat;
        let files = std::slice::from_ref(&file);
        let saved =
            for_operation(Some(operation), || store.receive_message(schedule, &message, files, Some(&follower)));
        assert!(
            matches!(store.previous(operation).unwrap(), Previous::Same(receipt) if receipt == *saved.as_ref().unwrap())
        );
        saved.unwrap()
    };

    let first = receive(1);
    let again = receive(2);

    assert_eq!(first, again, "a retry finds the same message and follow");
    assert!(matches!(&first, Saved::FollowedMessage(id, FollowId { .. }) if id.as_str() == "message"));
    assert!(chat.has(&file));
    assert_eq!(chat.texts(), ["do message"]);
}

#[test]
fn a_refused_message_leaves_no_file_event_or_receipt() {
    let mut chat = Chat::new();
    chat.store.stop_session(&mut chat.schedule, protocol::model::StoppedBy::Person, true).unwrap();
    let file = log_file("report");
    let mut message = Submission { from: agent(), timing: Timing::Now, ..later("message") };
    message.prompt.files = vec![file.id.clone()];
    let operation = Operation::new([1; 32], [2; 32]);

    let Chat { store, schedule, .. } = &mut chat;
    let files = std::slice::from_ref(&file);
    let received = for_operation(Some(operation), || store.receive_message(schedule, &message, files, None));

    assert_eq!(refused(received), Refusal::Stopping);
    assert!(matches!(chat.store.previous(operation).unwrap(), Previous::New));
    assert!(!chat.has(&file));
    assert!(chat.waiting().is_empty());
    let log = chat.store.read_events(&id(), Seq::new(1), 10, u64::MAX, false).unwrap();
    assert!(!log.iter().any(|event| matches!(event.body, EventBody::UserPrompt { .. })));
}
