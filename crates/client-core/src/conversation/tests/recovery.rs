use std::num::NonZeroU32;

use protocol::client::reader::{Body, Document, Field, Item, ItemId, Order, Part, PartRead, Partial, Span, Writing};
use protocol::client::v7::ClientToHub;
use protocol::client::window::{Change, Delta, INITIAL_ITEMS, MAX_SIDE, ReaderId, Snapshot, Window};
use protocol::event::ContentBlock;
use protocol::model::{InteractionMode, Place, Seq};
use rrpc::{Delivery, Error, Incoming, Opening, Pending, Request, Task};
use waiting::task::for_signal;

use super::reading_out::streaming;
use crate::client::Spoken;
use crate::client::queries::{Peer, Query, control_pipe};
use crate::conversation::{Do, Reading, ToVoice, VoiceText};
use crate::{ApplicationChannel, Hub};

struct Feed(flume::Receiver<Delivery>);

impl Incoming for Feed {
    fn ready(&self) -> bool {
        true
    }

    fn next(&mut self) -> Task<'_, Delivery> {
        Box::pin(async { self.0.recv_async().await.map_err(|_| Error::Disconnected) })
    }
}

struct Transcript {
    opening: Seq,
    live: flume::Receiver<Delivery>,
    history: Vec<Item>,
    parts: Peer,
}

impl rrpc::Link for Transcript {
    fn enqueue(&self, request: Request) -> rrpc::Result<Pending<Vec<u8>>> {
        assert_eq!(request.method.name, "Transcripts.read_part");
        self.parts.enqueue(request)
    }

    fn exchange(&self, request: Request) -> Task<'_, Opening> {
        Box::pin(async move {
            if request.method.name != "Transcripts.follow" {
                return Err(Error::Unsupported);
            }
            let (document, window): (Document, Window) = rrpc::decode(&request.input)?;
            assert_eq!(document, Document { chat: "s".into(), child: None });
            let (through, feed) = match window {
                Window::Around { item, before, after: 0, .. } => {
                    let end = self.history.iter().position(|i| i.order.id == item).unwrap();
                    let start = end.saturating_sub(before as usize);
                    let (send, feed) = flume::unbounded();
                    // The chat can advance while an earlier page arrives in batches.
                    let mut page = saved(&self.history[start..=end], 9, start > 0, None);
                    page.window = window;
                    page.later = true;
                    let mut first = page.clone();
                    let Change::Replace { newest, complete, .. } = &mut first.change else { unreachable!() };
                    newest.drain(..newest.len() - 1);
                    *complete = false;
                    send.send(value(&first)).unwrap();
                    send.send(value(&page)).unwrap();
                    (Seq::new(9), feed)
                }
                Window::LATEST => (self.opening, self.live.clone()),
                Window::Latest { .. } | Window::Around { .. } | Window::At { .. } => {
                    panic!("unexpected window {window:?}")
                }
            };
            let first = Snapshot { reader: ReaderId(1), through, writing: None };
            Ok(Opening::Accepted {
                initial: rrpc::encode(first)?,
                through: through.get(),
                next: Some(Box::new(Feed(feed))),
            })
        })
    }
}

fn value(delta: &Delta) -> Delivery {
    Delivery::Value(rrpc::encode(delta).unwrap(), delta.through.get())
}

fn saved(items: &[Item], through: u64, earlier: bool, writing: Option<Writing>) -> Delta {
    Delta {
        through: Seq::new(through),
        window: Window::LATEST,
        change: Change::Replace { newest: items.to_vec(), writing, complete: true, groups: vec![] },
        generation: 0,
        last: Place::new(through),
        earlier,
        later: false,
        waiting: None,
    }
}

fn block(seq: u64, member: u32, words: &str) -> Item {
    let id = ItemId { seq: Seq::new(seq), member };
    let position = Place::new(seq);
    let body = Body::Assistant {
        message_id: Some(format!("reply-{seq}").into()),
        model: None,
        first_index: None,
        block: Some(ContentBlock::text(words)),
    };
    let mut item = Item::new(Order { position, id }, position, 0, body);
    item.interaction = InteractionMode::Conversation;
    item
}

struct Listener {
    spoken: Spoken,
    live: flume::Sender<Delivery>,
    parts: flume::Receiver<Query>,
    reading: Reading,
}

impl Listener {
    async fn start(history: Vec<Item>, reconnect: bool) -> Self {
        let (live, updates) = flume::unbounded();
        let (send, parts) = flume::unbounded();
        let opening = if reconnect { history.last().unwrap().order.id.seq } else { Seq::FIRST };
        let transcript = Transcript { opening, live: updates, history, parts: Peer(send) };
        let (connection, _) = control_pipe("phone");
        let rpc = ApplicationChannel::new(ClientToHub::client(transcript).into());
        connection.use_client_seven_on(rpc, tokio::runtime::Handle::current()).unwrap();
        let hub = Hub::caught_up_on(&connection);
        let spoken = Spoken::start(&hub, "s".into(), reconnect.then_some(Seq::FIRST));
        let mut listener = Self { spoken, live, parts, reading: Reading::default() };
        listener.reading.through = Seq::FIRST;
        assert!(listener.next().await.is_empty());
        listener
    }

    async fn next(&mut self) -> Vec<Do> {
        let batch = for_signal("voice transcript", self.spoken.changes.recv_async()).await.unwrap();
        self.reading.changed(&batch.log, &batch.earlier)
    }

    async fn read(&self) -> Query {
        for_signal("full text", self.parts.recv_async()).await.unwrap()
    }

    async fn finish_preview(&self) {
        let query = self.read().await;
        let (part, _, _): (Part, Span, NonZeroU32) = rrpc::decode(&query.request.input).unwrap();
        assert_eq!(part.item, preview().order.id);
        query.answers(PartRead::Slice { part, start: 0, text: "Prefix".into(), total_bytes: 6 });
    }
}

fn say(id: u64, more: &str) -> Do {
    Do::Voice(ToVoice::Say { text: VoiceText(id), at: 0, more: more.into() })
}

#[tokio::test]
async fn coalescing_and_reconnect_keep_every_block_before_the_live_tail() {
    let count = INITIAL_ITEMS + MAX_SIDE + 1;
    let mut history = vec![block(1, 0, "Old"), block(2, 0, "First")];
    history.extend((0..count).map(|i| block(3, i, &i.to_string())));
    history.push(block(4, 0, "Last"));
    let mut expected = Vec::new();
    for (id, item) in (1..).zip(&history[1..]) {
        expected.push(say(id, item.text(Field::Body).unwrap()));
        expected.push(Do::Voice(ToVoice::End(VoiceText(id))));
    }
    expected.push(say(u64::from(count) + 3, "Live"));
    for reconnect in [false, true] {
        let mut listener = Listener::start(history.clone(), reconnect).await;
        let latest = &history[history.len() - INITIAL_ITEMS as usize..];
        let delta = saved(latest, 4, true, Some(Writing::new(streaming("live", "Live"))));
        listener.live.send(value(&delta)).unwrap();

        let spoken = listener.next().await;
        assert_eq!(spoken.len(), expected.len());
        assert_eq!(spoken, expected);
        assert_eq!(listener.reading.through(), Seq::new(4));
        listener.live.send(value(&delta)).unwrap();
        assert!(listener.next().await.is_empty());
    }
}

#[tokio::test(start_paused = true)]
async fn a_failed_read_retries_without_another_update_and_keeps_the_watch() {
    let mut listener = Listener::start(vec![], false).await;
    let writing = Some(Writing::new(streaming("reply-2", "Pre")));
    listener.live.send(value(&saved(&[], 1, false, writing))).unwrap();
    assert_eq!(listener.next().await, [say(1, "Pre")]);

    listener.live.send(value(&saved(&[preview()], 2, false, None))).unwrap();

    for error in [Error::Timeout, Error::Unavailable] {
        listener.read().await.respond.send(Err(error)).unwrap();
    }
    listener.finish_preview().await;
    assert_eq!(
        listener.next().await,
        [
            Do::Voice(ToVoice::Say { text: VoiceText(1), at: 3, more: "fix".into() }),
            Do::Voice(ToVoice::End(VoiceText(1)))
        ]
    );

    listener.live.send(value(&saved(&[block(3, 0, "Next")], 3, false, None))).unwrap();
    assert_eq!(listener.next().await, [say(2, "Next"), Do::Voice(ToVoice::End(VoiceText(2)))]);
}

fn preview() -> Item {
    let mut item = block(2, 0, "Pre");
    item.partials.push(Partial { field: Field::Body, version: Seq::new(2), bytes: 6 });
    item
}

#[tokio::test(start_paused = true)]
async fn a_reply_on_the_edge_of_two_recovery_pages_is_expanded_once() {
    let mut history = vec![block(1, 0, "Old"), preview()];
    history.extend((0..MAX_SIDE + INITIAL_ITEMS - 1).map(|i| block(3, i, "Later")));
    let latest = &history[history.len() - INITIAL_ITEMS as usize..];
    let delta = saved(latest, 3, true, None);
    let mut listener = Listener::start(history, false).await;
    listener.live.send(value(&delta)).unwrap();

    listener.read().await.respond.send(Err(Error::Timeout)).unwrap();
    listener.finish_preview().await;
    let spoken = listener.next().await;
    assert_eq!(spoken[0], say(1, "Prefix"));
    assert_eq!(spoken[2], say(2, "Later"));
    assert!(listener.parts.is_empty());
}

#[tokio::test(start_paused = true)]
async fn dropping_the_reader_cancels_the_wait_between_attempts() {
    let listener = Listener::start(vec![], false).await;
    listener.live.send(value(&saved(&[preview()], 2, false, None))).unwrap();
    let failed = listener.read().await;
    failed.respond.send(Err(Error::Overloaded)).unwrap();
    waiting::task::wait("the reader to receive the error", || failed.respond.is_disconnected()).await;
    assert!(listener.parts.is_empty());

    let closed = listener.spoken.changes.clone();
    drop(listener.spoken);
    assert!(for_signal("reader stopped", closed.recv_async()).await.is_err());
    assert!(listener.parts.is_empty());
}
