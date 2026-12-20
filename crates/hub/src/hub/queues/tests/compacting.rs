use protocol::client::ErrorCode;
use protocol::client::agent::PromptSent;
use protocol::event::{EventBody, SessionEvent, TurnOutcome};
use protocol::model::{ClientMessageId, QueuedCompaction, Seq};
use protocol::prompt::Prompt;

use super::turns::{Chat, ids, sent_at};
use crate::hub::stand_in_workers::{TIMEOUT, opened};
use crate::session::Unready;

/// One whose agent is at work on the prompt the chat was sent, and has opened its conversation, so it has something to
/// compact.
async fn at_work(dir: &std::path::Path) -> Chat {
    let chat = Chat::at_work(dir).await;
    let launched = chat.asked.launches(&chat.id).pop().expect("the prompt launched an agent");
    chat.says([opened(&launched.start)]).await;
    chat
}

impl Chat {
    async fn send(&self, id: &str, text: &str) -> Result<PromptSent, protocol::client::ApiError> {
        self.hub.session_send(self.id.clone(), Some(id.into()), Prompt::new(text), None, Unready::Queued).await
    }

    /// Where each compaction the agent has been asked for is recorded, once it has been asked for `count`.
    async fn compactions_given(&self, count: usize) -> Vec<Seq> {
        let given = || {
            let given = self.asked.compactions_given(&self.id);
            if given.len() >= count { Ok(given) } else { Err(format!("the agent was asked for only {given:?}")) }
        };
        waiting::task::until_ok(TIMEOUT, given).await
    }
}

fn compactions_asked(events: &[SessionEvent]) -> Vec<(Seq, Option<&str>, Option<&str>)> {
    events
        .iter()
        .filter_map(|e| {
            let EventBody::CompactionAsked { client_msg_id, keeping } = &e.body else { return None };
            Some((e.seq, client_msg_id.as_ref().map(ClientMessageId::as_str), keeping.as_deref()))
        })
        .collect()
}

/// Sent again, it's the one queued, and so is one asked for with `Compact` meanwhile, since a second would compact
/// what the first just did.
#[tokio::test]
async fn a_compaction_asked_for_mid_turn_is_queued_once_and_asked_of_the_agent_once_the_turn_ends() {
    let dir = tempfile::tempdir().unwrap();
    let chat = at_work(dir.path()).await;

    let typed = chat.send("typed", "/compact The API").await.unwrap();
    let again = chat.send("typed", "/compact The API").await.unwrap();
    chat.hub.session_compact(chat.id.clone(), Some("button".into()), None).await.unwrap();
    let (meanwhile, queued) = (chat.log(), chat.record().queued);
    chat.finishes(None, TurnOutcome::Success).await;
    let given = chat.compactions_given(1).await;

    assert!(matches!((typed, again), (PromptSent::Queued { .. }, PromptSent::Queued { .. })));
    assert_eq!(ids(&queued), ["typed"]);
    assert_eq!(queued[0].compaction, Some(QueuedCompaction { keeping: Some("The API".into()) }));
    assert_eq!(compactions_asked(&meanwhile), [], "nothing is asked mid-turn");
    crate::hub::tests::flushed(&chat.hub.live_session(&chat.id).await.unwrap()).await;
    let events = chat.log();
    assert_eq!(compactions_asked(&events), [(given[0], Some("typed"), Some("The API"))]);
    let dispatched: Vec<_> = events
        .iter()
        .filter_map(|event| {
            let EventBody::Diagnostic { fact } = &event.body else { return None };
            let protocol::event::diagnostic::Report::PromptDispatched { prompt_seq } = **fact else { return None };
            Some(prompt_seq)
        })
        .collect();
    assert_eq!(dispatched, chat.given(1).await, "compacting leaves the last prompt delivery alone");
    assert!(chat.record().queued.is_empty(), "it came out of the queue as it was recorded");
}

/// `Compact` mid-turn queues a `/compact`, which a client from before compactions were queued shows.
#[tokio::test]
async fn compact_now_mid_turn_queues_a_compact_that_says_what_to_keep() {
    let dir = tempfile::tempdir().unwrap();
    let chat = at_work(dir.path()).await;

    chat.hub.session_compact(chat.id.clone(), Some("button".into()), Some(" The tests ".into())).await.unwrap();
    let queued = chat.record().queued;
    chat.finishes(None, TurnOutcome::Success).await;
    let given = chat.compactions_given(1).await;

    assert_eq!((ids(&queued), queued[0].prompt.text.as_str()), (vec!["button"], "/compact The tests"));
    assert_eq!(compactions_asked(&chat.log()), [(given[0], Some("button"), Some("The tests"))]);
}

/// Between turns it's asked at once, and sent again it's the one asked, though the agent is busy compacting by then.
/// `session_prompt`, whose reply can't say it was queued, sends one mid-turn as a prompt.
#[tokio::test]
async fn a_compact_typed_between_turns_is_asked_at_once_and_once() {
    let dir = tempfile::tempdir().unwrap();
    let chat = at_work(dir.path()).await;
    chat.finishes(None, TurnOutcome::Success).await;

    let first = chat.send("m", "/compact").await.unwrap();
    let again = chat.send("m", "/compact").await.unwrap();
    let given = chat.compactions_given(1).await;
    let (prompted, _) =
        chat.hub.session_prompt(chat.id.clone(), Some("p".into()), Prompt::new("/compact"), None).await.unwrap();

    assert_eq!(first, PromptSent::Recorded { seq: given[0], duplicate: false });
    assert_eq!(again, PromptSent::Recorded { seq: given[0], duplicate: true });
    let events = chat.log();
    assert_eq!(compactions_asked(&events), [(given[0], Some("m"), None)]);
    assert_eq!(sent_at(&events, "p"), Some(prompted), "while it compacts, a prompt");
}

/// However it's asked, there's nothing to compact before the agent has had a turn.
#[tokio::test]
async fn compacting_before_any_conversation_is_refused_and_nothing_is_recorded_or_queued() {
    let dir = tempfile::tempdir().unwrap();
    let chat = Chat::idle(dir.path()).await;

    let now = chat.hub.session_compact(chat.id.clone(), None, None).await.map_err(|e| e.code);
    let typed = chat.send("typed", "/compact").await.map_err(|e| e.code);
    let queued = chat.queue("queued", Prompt::new("/compact")).await.map_err(|e| e.code);

    assert_eq!(
        (now.err(), typed.err(), queued.err()),
        (Some(ErrorCode::Conflict), Some(ErrorCode::Conflict), Some(ErrorCode::Conflict))
    );
    assert_eq!(compactions_asked(&chat.log()), []);
    assert!(chat.record().queued.is_empty());
}

/// The hub reads a queued prompt again as it changes. A compaction can't steer the turn, so its arrow is refused, and
/// it stays queued.
#[tokio::test]
async fn a_queued_prompt_is_a_compaction_while_it_says_compact_and_isnt_sent_into_a_turn() {
    let dir = tempfile::tempdir().unwrap();
    let chat = at_work(dir.path()).await;
    chat.queue("q", Prompt::new("later")).await.unwrap();

    let compacting = chat.change("q", "/compact The tests").await.unwrap().queued;
    let now = chat.hub.session_send_queued(chat.id.clone(), "q".into()).await.map_err(|e| e.code);
    let prompting = chat.change("q", "later after all").await.unwrap().queued;

    assert_eq!(compacting[0].compaction, Some(QueuedCompaction { keeping: Some("The tests".into()) }));
    assert_eq!(now.err(), Some(ErrorCode::Conflict));
    assert_eq!(ids(&prompting), ["q"]);
    assert_eq!(prompting[0].compaction, None);
    assert_eq!(compactions_asked(&chat.log()), []);
}
