//! What a prompt still in the queue allows, and what's left of one that's gone.

use hub_scheduling::Refusal;
use protocol::attachment::{Attachment, MediaType};
use protocol::capability::settings::Settings;
use protocol::event::EventBody;
use protocol::model::{AgentAccount, ChatId, FollowId, ModelName, Seq};
use protocol::prompt::PromptFrom;

use super::super::super::operations::{Operation, Previous, Saved, for_operation};
use super::super::super::tests::{another_workspace, store_with_chat};
use super::super::super::{AddedBy, Store, StoreError, lock};
use super::super::{Schedule, Submitted};
use crate::scheduling::{Disposition, Ending, PromptEdit, PromptEditor, PromptRecord, Submission, Timing};

struct Chat {
    store: Store,
    schedule: Schedule,
    _dir: tempfile::TempDir,
}

impl Chat {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        Self { store: store_with_chat(dir.path()), schedule: Schedule::new(id()), _dir: dir }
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
        if submission.from == PromptFrom::Person {
            submission.device = Some("laptop".into());
        }
        submission.prompt.files = vec![file.id.clone()];
        self.submit(&submission).unwrap();
        file
    }

    fn edit(&mut self, prompt: &str, revision: u64, text: &str, editor: PromptEditor) -> Result<u64, StoreError> {
        let edit = PromptEdit { id: prompt.into(), revision, text: text.into(), editor };
        self.store.edit_prompt(&mut self.schedule, edit, |_, _| None)
    }

    fn remove(&mut self, prompt: &str, by: &PromptFrom) -> Result<(), StoreError> {
        self.store.withdraw_prompt(&mut self.schedule, &prompt.into(), by)
    }

    fn send_now(&mut self, prompt: &str) -> Result<(), StoreError> {
        self.store.send_prompt_now(&mut self.schedule, &prompt.into())
    }

    /// As a hub that starts again reads it, once it's the same as what the chat's task has in memory.
    fn waiting(&mut self) -> Vec<PromptRecord> {
        let saved = self.store.saved_schedule(&id()).unwrap().queue;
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

fn id() -> ChatId {
    "s".into()
}

fn later(prompt: &str) -> Submission {
    hub_scheduling::testing::submission(prompt, Timing::Later)
}

fn desktop() -> PromptEditor {
    PromptEditor::Person("desktop".into())
}

fn agent() -> PromptFrom {
    PromptFrom::Chat { chat: "other".into() }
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
    let selection = chat.store.chat_selection(&id()).unwrap();
    let another = Settings { model: Some(ModelName::named("another-model")), ..Settings::default() };
    chat.store.configures(&id(), &another).unwrap();
    chat.queue("b");

    chat.edit("a", 0, "changed", desktop()).unwrap();
    assert!(chat.submit(&later("a")).unwrap().again);
    assert_eq!(chat.texts(), ["changed", "do b"]);
    chat.edit("a", 1, " ", desktop()).unwrap();
    assert_eq!(refused(chat.edit("b", 0, " ", desktop())), Refusal::Empty);

    assert_eq!(chat.texts(), [" ", "do b"], "a file can go by itself");
    let [a, b] = &chat.waiting()[..] else { panic!("both wait") };
    assert_eq!(a.prompt.files, [file]);
    assert_eq!(a.prompt.selection.as_deref(), Some(&selection));
    assert_ne!(b.prompt.selection.as_deref(), Some(&selection));
}

#[test]
fn only_changes_to_the_saved_queue_wake_its_readers() {
    let Chat { store, _dir, .. } = Chat::new();
    let edit = |text: &str| PromptEdit { id: "a".into(), revision: 0, text: text.into(), editor: desktop() };
    let queue = ["controls", "queue"];
    store.sends("s", &later("a"));
    for views in [&queue[..], &[]] {
        let woken = store.watches("s");
        store.plays("s", |chat| store.edit_prompt(chat, edit("changed"), |_, _| None));
        assert_eq!(woken(), views);
    }
    let woken = store.watches("s");
    let stale = store.edit_prompt(&mut Schedule::new(id()), edit("stale"), |_, _| None);
    assert_eq!(refused(stale), Refusal::EditConflict);
    assert!(woken().is_empty());
    store.sends("s", &later("b"));
    let woken = store.watches("s");
    store.plays("s", |chat| store.withdraw_prompt(chat, &"b".into(), &PromptFrom::Person));
    assert_eq!(woken(), queue);
    let woken = store.watches("s");
    store.plays("s", |chat| store.send_prompt_now(chat, &"a".into()));
    woken();
}

#[test]
fn a_stale_edit_cannot_replace_another_devices_text_and_a_retry_keeps_its_author() {
    let mut chat = Chat::new();
    chat.queue("a");
    let laptop = || PromptEditor::Person("laptop".into());

    assert_eq!(chat.edit("a", 0, "changed", laptop()).unwrap(), 1);
    let saved = chat.waiting();
    assert_eq!(saved[0].revision, 1);
    assert_eq!(saved[0].device, Some("laptop".into()));

    assert_eq!(refused(chat.edit("a", 0, "stale", desktop())), Refusal::EditConflict);
    assert_eq!(chat.waiting(), saved);
    assert_eq!(chat.edit("a", 0, "changed", desktop()).unwrap(), 1);
    assert_eq!(chat.waiting(), saved);

    chat.edit("a", 1, "do a", desktop()).unwrap();
    assert_eq!(refused(chat.edit("a", 0, "stale", laptop())), Refusal::EditConflict);
    let latest = chat.waiting();
    assert_eq!(latest[0].revision, 2);
    assert_eq!(latest[0].prompt.text, "do a");
    assert_eq!(latest[0].device, Some("desktop".into()));
}

#[test]
fn a_removed_prompt_cant_come_back_and_leaves_none_of_its_text() {
    let mut chat = Chat::new();
    chat.queue("a");
    chat.queue("b");

    for _ in 0..2 {
        chat.remove("a", &PromptFrom::Person).unwrap();
    }

    assert_eq!(refused(chat.edit("a", 0, "too late", desktop())), Refusal::Missing);
    assert_eq!(refused(chat.send_now("a")), Refusal::Missing);
    assert_eq!(chat.submit(&later("a")).unwrap(), Submitted { at: None, again: true });
    assert_eq!(chat.texts(), ["do b"]);
    let removed = chat.store.scheduled_prompt(&id(), &"a".into()).unwrap();
    assert_eq!(removed.disposition, Disposition::Ended { how: Ending::Removed });
    assert!(!removed.has_contents);
}

#[test]
fn a_prompt_already_sent_cant_be_changed_removed_or_sent_twice() {
    let mut chat = Chat::new();
    chat.queue("a");
    chat.send_now("a").unwrap();
    let sent = chat.waiting();

    assert_eq!(refused(chat.edit("a", 0, "too late", desktop())), Refusal::AlreadySent);
    assert_eq!(refused(chat.remove("a", &PromptFrom::Person)), Refusal::AlreadySent);
    chat.send_now("a").unwrap();

    assert_eq!(chat.waiting(), sent);
    assert_eq!(chat.store.read_events(&id(), Seq::new(1), 10, u64::MAX, false).unwrap().len(), 1);
}

#[test]
fn removing_a_prompt_lets_go_of_only_the_files_another_chat_brought() {
    let edits = [
        (PromptFrom::Person, PromptEditor::Chat("other".into()), agent(), true),
        (agent(), desktop(), PromptFrom::Person, false),
    ];
    for (writer, editor, expected, kept) in edits {
        let mut chat = Chat::new();
        let file = chat.queue_with_file("a", writer);
        let before = chat.waiting().pop().unwrap();
        chat.edit("a", 0, "edited", editor).unwrap();
        let device = (expected == PromptFrom::Person).then(|| "desktop".into());
        let after = chat.waiting().pop().unwrap();
        assert_eq!((after.from, after.device), (expected, device));
        assert_eq!((after.origin, after.intent), (before.origin, before.intent));

        chat.remove("a", &PromptFrom::Person).unwrap();

        assert_eq!(chat.has(&file), kept);
        assert_eq!(chat.store.scheduled_prompt(&id(), &"a".into()).unwrap().device, None);
    }
}

#[test]
fn once_a_chat_closes_only_the_person_can_change_its_queue() {
    let mut chat = Chat::new();
    chat.queue("a");
    chat.queue("b");
    chat.store.change_closed(&mut chat.schedule, true, false).unwrap();

    assert!(matches!(
        chat.edit("a", 0, "changed", PromptEditor::Chat("other".into())),
        Err(StoreError::Refused(Refusal::ChatClosed))
    ));
    assert!(matches!(chat.remove("a", &agent()), Err(StoreError::Refused(Refusal::ChatClosed))));
    assert!(matches!(chat.send_now("a"), Err(StoreError::Refused(Refusal::ChatClosed))));
    assert_eq!(chat.texts(), ["do a", "do b"]);

    chat.edit("a", 0, "changed", desktop()).unwrap();
    chat.remove("b", &PromptFrom::Person).unwrap();
    assert_eq!(chat.texts(), ["changed"]);
}

#[test]
fn a_person_is_active_when_they_queue_a_prompt_but_not_when_it_goes_or_another_chat_sends_one() {
    let mut chat = Chat::new();
    let forget = "UPDATE chats SET user_active_at_ms = 1; UPDATE workspaces SET user_active_at_ms = 1";
    let forget = |chat: &Chat| lock(&chat.store.writer).execute_batch(forget).unwrap();
    let active = |chat: &Chat| {
        let at = lock(&chat.store.reader)
            .query_row(
                "SELECT user_active_at_ms FROM chats WHERE id=?",
                [id().as_str()],
                crate::store::OneValue::read::<Option<i64>>,
            )
            .unwrap();
        (at, chat.store.get_workspace(&"w".into()).unwrap().user_active_at_ms)
    };

    let under = AgentAccount { id: Some("claude-0123456789abcdef".into()), logged_in: true, ..AgentAccount::default() };
    chat.store.launched_under(&id(), &under).unwrap();
    forget(&chat);
    chat.queue("a");
    let (active_at, workspace) = active(&chat);
    let used = chat.schedule.take_committed().unwrap().account.unwrap().used_at_ms;
    assert_eq!(used, active_at, "so does the account it's on");
    assert!(active_at > Some(1), "{active_at:?}");
    assert_eq!(workspace, active_at);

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
    let sender = crate::store::tests::new_chat("other", "elsewhere");
    chat.store.create_chat(&sender, crate::store::Creation::Seed).unwrap().unwrap();
    let file = log_file("report");
    let mut message = Submission { from: agent(), timing: Timing::Now, ..later("message") };
    message.prompt.files = vec![file.id.clone()];
    let follower = ChatId::from("other");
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
    chat.store.stop_chat(&mut chat.schedule, protocol::model::StoppedBy::Person, true).unwrap();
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
