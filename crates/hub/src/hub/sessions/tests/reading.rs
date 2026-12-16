use protocol::client::HubNotice;
use protocol::model::{Place, Seq, Session, SessionId};
use protocol::prompt::Prompt;

use crate::hub::Notices;
use crate::hub::stand_in_workers::{a_chat, a_turn, hub_with_stand_in_workers};

#[tokio::test]
async fn a_client_without_search_filters_only_gets_the_literal_phrase() {
    use protocol::client::log::TranscriptSearch;

    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    for text in ["MCP hub", "hub MCP"] {
        a_turn(&hub, &asked, &chat.id, Prompt::new(text), None).await;
    }
    let search = TranscriptSearch { query: "MCP hub".into(), scope: None };
    let reply = hub.transcript_search(search).await.unwrap();
    assert_eq!(reply.groups[0].count, 1);
}

#[tokio::test]
async fn a_read_asking_for_no_events_is_sent_one_by_seq_and_by_place() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    a_turn(&hub, &asked, &chat.id, Prompt::new("look around"), None).await;

    let by_seq = hub.session_read(chat.id.clone(), Seq::new(1), 0, None, false).await.unwrap();
    let by_place = hub.session_read_places(chat.id.clone(), None, Place::new(1), 0, None, false).await.unwrap();

    assert_eq!(by_seq.events.len(), 1);
    assert_eq!(by_place.events.len(), 1);
}

fn told_of(feed: &mut Notices, chat: &SessionId) -> Vec<Session> {
    std::iter::from_fn(|| feed.try_recv().ok().map(std::sync::Arc::unwrap_or_clone))
        .filter_map(|notice| {
            let HubNotice::Session(told) = notice else { return None };
            (told.id == *chat).then_some(told)
        })
        .collect()
}

/// Which reply is read is the store's to keep. Every client is told of each change to it.
#[tokio::test]
async fn a_reply_stays_unread_until_someone_reads_it_and_every_client_is_told_as_its_read_or_marked_unread() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    a_turn(&hub, &asked, &chat.id, Prompt::new("go"), None).await;
    let replied = hub.store.get_session(&chat.id).unwrap().session;
    let mut feed = hub.subscribe_feed();

    hub.session_mark_read(chat.id.clone(), replied.reply_seq).await.unwrap();
    let on_reading = told_of(&mut feed, &chat.id);
    hub.session_mark_unread(chat.id.clone()).await.unwrap();
    let on_marking_unread = told_of(&mut feed, &chat.id);

    assert!(replied.unread(), "the turn's end is an unread reply");
    let unread = |told: &[Session]| told.iter().map(Session::unread).collect::<Vec<_>>();
    assert_eq!(unread(&on_reading), [false], "told once it's read");
    assert_eq!(unread(&on_marking_unread), [true], "told once it's marked unread");
}
