//! Another chat's commit can add to a chat while its own task still goes by what it read before.

use protocol::event::EventBody;
use protocol::model::{ChatId, ClientMessageId, FollowNews, PullRequestNumber, Seq, StoppedBy};
use protocol::prompt::{Prompt, PromptFrom};

use super::super::super::tests::store_with_chat;
use super::super::super::{Fact, Store, StoreError, lock, now_ms};
use super::super::{Schedule, submit_on};
use crate::lifecycle::{Evidence, Input};
use crate::scheduling::{Attempt, Disposition, Ending, Refusal, ScheduleControl, Submission, Timing};

fn id() -> ChatId {
    "s".into()
}

/// As the commit that ends another chat's turn sends it.
fn tell(store: &Store, prompt: &str) -> Result<(), StoreError> {
    let news = FollowNews::Closed { pull_request: PullRequestNumber::try_from(7).unwrap() };
    let from = PromptFrom::Follow { follow: "f".into(), news };
    let news = Submission::new(prompt.into(), Prompt::new("#7 was closed"), from, Timing::Now);
    let mut writer = lock(&store.writer);
    let tx = writer.transaction()?;
    submit_on(&tx, &id(), now_ms(), &news, None)?;
    Ok(tx.commit()?)
}

fn waiting(chat: &mut Schedule, store: &Store) -> Vec<ClientMessageId> {
    chat.read(store).unwrap().queue.iter().map(|prompt| prompt.id.clone()).collect()
}

#[test]
fn stop_also_withdraws_news_the_chat_hasnt_noticed_yet() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let mut chat = Schedule::new(id());
    assert!(chat.read(&store).unwrap().queue.is_empty());
    tell(&store, "news").unwrap();
    assert!(waiting(&mut chat, &store).is_empty(), "it hasn't noticed");

    store.stop_chat(&mut chat, StoppedBy::Person, false).unwrap();

    assert!(waiting(&mut chat, &store).is_empty());
    let news = store.scheduled_prompt(&id(), &"news".into()).unwrap();
    assert_eq!(news.disposition, Disposition::Ended { how: Ending::Withdrawn(Attempt::NotDelivered) });
    let saved = store.saved_schedule(&id()).unwrap();
    assert_eq!((saved.control, saved.queue), (ScheduleControl::Stopped, vec![]));
    let log = store.read_events(&id(), Seq::new(1), 10, u64::MAX, false).unwrap();
    let [sent, dropped] = &log[..] else { panic!("{log:?}") };
    assert!(matches!(dropped.body, EventBody::PromptDropped { prompt } if prompt == sent.seq));
}

#[test]
fn a_chat_notices_news_before_it_decides_and_leaves_telling_clients_to_whoever_sent_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let mut chat = Schedule::new(id());
    chat.read(&store).unwrap();
    chat.refresh(&store).unwrap();
    assert!(chat.take_committed().is_none(), "nothing has changed");

    tell(&store, "news").unwrap();
    chat.refresh(&store).unwrap();

    assert_eq!(waiting(&mut chat, &store), ["news".into()]);
    assert!(chat.take_committed().is_none());
    assert_eq!(chat.logged_through(), Some(store.diagnostic_chat(id()).unwrap().last_seq));
}

#[test]
fn a_hold_first_read_while_committing_is_still_reported() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    store.workspace_ready(&"w".into(), "/w", &"alder".into(), "main").unwrap();
    let mut chat = Schedule::new(id());
    let mut says = || {
        store.log(&mut chat, &protocol::fixtures::events::text("m", "Looking")).unwrap();
        chat.take_committed().unwrap().facts
    };
    says();
    assert_eq!(says(), []);
    store.advance_workspace(&"w".into(), Input::ArchiveAnyway, None).unwrap().unwrap();
    assert_eq!(says(), [Fact::Work]);
}

#[test]
fn news_is_kept_while_an_archive_can_still_be_called_off_but_not_once_it_goes_ahead() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let workspace = "w".into();
    store.workspace_ready(&workspace, "/w", &"alder".into(), "main").unwrap();
    let claimed = store.advance_workspace(&workspace, Input::ArchiveAnyway, None).unwrap().unwrap();

    tell(&store, "news").unwrap();
    assert_eq!(waiting(&mut Schedule::new(id()), &store), ["news".into()]);

    let goes_ahead = Input::Observed(claimed.view.action().unwrap(), Evidence::AdmissionClosed);
    store.advance_workspace(&workspace, goes_ahead, None).unwrap().unwrap();
    assert!(matches!(tell(&store, "late"), Err(StoreError::Refused(Refusal::WorkspaceNotOpen))));
}
