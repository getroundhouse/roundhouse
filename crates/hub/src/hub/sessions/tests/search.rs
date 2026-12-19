use protocol::client::records::{ArchiveChange, ChangeArchive};
use protocol::fixtures::events::user_prompt;
use protocol::model::SetupStatus;

use crate::hub::stand_in_workers::{TIMEOUT, a_chat, hub_with_stand_in_workers};
use crate::store::{Ended, Move};

#[tokio::test]
async fn transcripts_are_read_ahead_as_the_hub_serves_and_again_once_a_deletion_forgets_them() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _asked) = hub_with_stand_in_workers(dir.path());
    let (_kept, chat) = a_chat(&hub).await;
    let (gone, other) = a_chat(&hub).await;
    hub.store.seed_events(&chat.id, &[(1, user_prompt("first message"))]).unwrap();
    hub.store.seed_events(&other.id, &[(1, user_prompt("second message"))]).unwrap();
    assert_eq!(hub.store.search_unread(), 2);
    let serving = tokio::spawn(hub.clone().keep_search_warm());
    let read = || hub.store.search_unread() == 0;
    waiting::task::until(TIMEOUT, "the transcripts weren't read ahead", read).await;

    // Setup ending is a change to the workspace, which the deletion would refuse as one it hadn't seen.
    let set_up = || hub.store.get_workspace(&gone.id).unwrap().setup == SetupStatus::Succeeded;
    waiting::task::until(TIMEOUT, "the workspace's setup didn't end", set_up).await;
    let (archived, _) = hub.store.end_move(&gone.id, Move::Archive, Ended::Done).unwrap();
    let emptied = hub.store.search_emptied();
    let delete = ChangeArchive { id: gone.id, expected: archived.rev, change: ArchiveChange::Delete };
    hub.change_archive(delete).await.unwrap();

    assert!(emptied.has_changed().unwrap());
    waiting::task::until(TIMEOUT, "the transcripts weren't read again", read).await;
    serving.abort();
}
