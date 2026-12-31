#![cfg(test)]

use std::fmt::Write;
use std::sync::atomic::{AtomicUsize, Ordering};

use client_core::{TranscriptReader, View};
use protocol::client::reader::Document;
use protocol::client::transcripts::TranscriptsClient;
use protocol::client::window::{Change, Window};
use protocol::event::{ChatEvent, EventBody};
use protocol::model::ChatId;

use crate::support::{Gate, TestDaemon, assert_gapless, assistant_text, is_alive, wait_until, writing};

#[test]
fn work_continues_with_no_client_and_a_new_client_catches_up_with_no_gaps() {
    let daemon = TestDaemon::start();
    // The reply goes on until this exists, so it's still streaming once the client has gone.
    let done = daemon.path("done");
    let (chat_id, agent_pid) = {
        let client = daemon.client();
        let (_, chat) = daemon.workspace(&client);
        let script = format!("slow-until:{}:chunk; say:after the client left", done.display());
        client.chat_prompt(&chat.id, &script, None).unwrap();
        let hub = daemon.hub();
        let open = hub.hub().open_transcript(&chat.id, View::Own);
        wait_until("streaming text", || writing(&open).contains("chunk3"));
        let agent_pid = crate::support::started_pid(&daemon.events(&chat.id)).unwrap();
        (chat.id, agent_pid)
        // The client disconnects here, mid-turn.
    };
    let watcher = daemon.client();
    wait_until("the hub to see the client leave", || watcher.hub_status().unwrap().clients == 1);
    assert_eq!(
        test_hub::listed_chat(&watcher, &chat_id).activity.status,
        protocol::client::chat_controls::ChatStatus::Working
    );
    assert!(is_alive(agent_pid), "the agent must outlive its client");
    std::fs::write(&done, "").unwrap();

    let client = daemon.client();
    let events = daemon.wait_for_turn_end(&client, &chat_id, 1);
    assert_gapless(&events);
    assert!(assistant_text(&events).contains("after the client left"), "the agent went on with nobody attached");

    let hub = daemon.hub();
    let open = hub.hub().open_transcript(&chat_id, View::Own);
    check_turn(&open, &events);
    let total = events.len();

    client.chat_prompt(&chat_id, "say:still here", None).unwrap();
    let events = daemon.wait_for_turn_end(&client, &chat_id, 2);
    assert!(assistant_text(&events).ends_with("still here"));
    assert!(!events.iter().skip(total).any(|e| matches!(e.body, EventBody::AgentStarted { .. })));
}

#[test]
fn the_streaming_prefix_gives_way_to_exactly_one_copy_of_every_chunk() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    let streaming = Gate::new(&daemon, "streaming");
    client.chat_prompt(&chat.id, &format!("slow-until:{streaming}:x"), None).unwrap();
    let hub = daemon.hub();
    let open = hub.hub().open_transcript(&chat.id, View::Own);
    wait_until("a chunk after the first", || writing(&open).contains("x1 "));
    let streamed = writing(&open);
    streaming.open();
    let saved = daemon.wait_for_turn_end(&client, &chat.id, 1);

    let sent = std::fs::read_to_string(format!("{streaming}.said")).unwrap().lines().count();
    let every_chunk = Vec::from_iter((0..sent).map(|i| format!("x{i} "))).concat();
    assert!(every_chunk.starts_with(&streamed));
    assert_eq!(assistant_text(&saved), every_chunk);
    check_turn(&open, &saved);
}

#[test]
fn clients_attaching_during_a_burst_never_see_a_chunk_twice_or_miss_one() {
    // Stay within the preview budget so every snapshot starts with the first chunk.
    const CHUNKS: usize = 20_000;
    const BATCH: usize = 5_000;
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    let clients = Vec::from_fn(4, |_| (daemon.client(), AtomicUsize::new(0)));
    let mut expected = String::new();
    let mut checkpoints = Vec::new();
    for i in 0..CHUNKS {
        write!(expected, "{i} ").unwrap();
        if (i + 1).is_multiple_of(BATCH) {
            checkpoints.push((i + 1, expected.len()));
        }
    }

    let file = daemon.path("burst");
    client.chat_prompt(&chat.id, &format!("burst:{CHUNKS}:{BATCH}:{}", file.display()), None).unwrap();
    {
        let hub = daemon.hub();
        let open = hub.hub().open_transcript(&chat.id, View::Own);
        wait_until("the first chunk", || !writing(&open).is_empty());
    }

    let mid_stream = std::thread::scope(|scope| {
        let attachers: Vec<_> = clients
            .iter()
            .map(|(attacher, snapshot)| scope.spawn(|| attach_during_burst(attacher, &chat.id, &expected, snapshot)))
            .collect();
        // Even if the hub coalesces a whole batch, each client must attach at its end before the agent can go on.
        for (sent, bytes) in checkpoints {
            wait_until(&format!("all clients to attach after {sent} chunks"), || {
                clients.iter().all(|(_, snapshot)| snapshot.load(Ordering::Relaxed) == bytes)
            });
            Gate::new(&daemon, &format!("burst.{sent}")).open();
        }
        attachers.into_iter().map(|attacher| attacher.join().unwrap()).sum::<usize>()
    });
    assert!(mid_stream >= 10, "only {mid_stream} attaches saw the text grow");
    let events = daemon.wait_for_turn_end(&client, &chat.id, 1);
    assert_eq!(assistant_text(&events), expected, "the durable message is the whole text");
}

fn attach_during_burst(
    client: &client_core::Connection,
    chat: &ChatId,
    expected: &str,
    snapshot: &AtomicUsize,
) -> usize {
    let doc = Document { chat: chat.clone(), child: None };
    let prefix = |writing: protocol::client::reader::Writing| {
        assert!(!writing.partial);
        let text: String = writing.tail.messages.iter().flat_map(|m| &m.blocks).map(|b| b.text.as_str()).collect();
        assert!(expected.starts_with(&text), "diverged from the numbered chunks at length {}", text.len());
        text
    };
    let mut mid_stream = 0;
    let mut minimum = 1;
    loop {
        let mut watch =
            client.snapshot(|api: TranscriptsClient| api.follow(doc.clone(), Window::LATEST).watch()).unwrap();
        let seen = prefix(watch.initial.writing.take().expect("the agent is still writing"));
        assert!(seen.len() >= minimum, "expected at least {minimum} bytes on attach, got {}", seen.len());
        snapshot.store(seen.len(), Ordering::Relaxed);

        // Loading history can repeat the snapshot. Keep the watch until it carries new text or the message is saved.
        let growth = test_hub::block_on(waiting::task::for_signal("more chunks or the saved message", async {
            let mut loaded = false;
            loop {
                let rrpc::Update::Value(delta) = watch.next().await.unwrap() else {
                    panic!("a live transcript update")
                };
                let writing = match delta.change {
                    Change::Writing(writing) => writing,
                    Change::Replace { writing, .. } => {
                        loaded = true;
                        writing
                    }
                    Change::Patch { writing, .. } if loaded => writing,
                    other => panic!("unexpected update {other:?}"),
                };
                let writing = writing?;
                let next = prefix(writing);
                assert!(next.starts_with(&seen));
                if next.len() > seen.len() {
                    return Some(next.len());
                }
            }
        }));
        let Some(bytes) = growth else {
            assert_eq!(seen, expected);
            return mid_stream;
        };
        minimum = bytes;
        mid_stream += 1;
    }
}

fn check_turn(open: &TranscriptReader, saved: &[ChatEvent]) {
    let document = open.document();
    wait_until("the complete transcript through the turn end", || {
        open.read(|log| log.complete() && log.through() >= saved.last().unwrap().seq)
    });
    let events = open.read(|log| {
        assert!(!log.earlier() && !log.later());
        log.loaded_items().iter().map(|item| item.event(&document)).collect::<Vec<_>>()
    });
    let prompts = |events: &[ChatEvent]| {
        events.iter().filter(|e| matches!(e.body, EventBody::UserPrompt { .. })).map(|e| e.seq).collect::<Vec<_>>()
    };
    assert_eq!(prompts(&events), prompts(saved));
    assert_eq!(assistant_text(&events), assistant_text(saved));
}

#[test]
fn an_open_chat_carries_on_from_where_it_got_to_on_a_new_connection() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, chat) = daemon.workspace(&client);
    let hub = daemon.hub();
    let open = hub.hub().open_transcript(&chat.id, View::Own);
    client.chat_prompt(&chat.id, "say:before", None).unwrap();
    check_turn(&open, &daemon.wait_for_turn_end(&client, &chat.id, 1));

    drop(client);
    daemon.kill_hub();
    daemon.start_hub();
    let client = daemon.client();
    client.chat_prompt(&chat.id, "say:after", None).unwrap();

    let saved = daemon.wait_for_turn_end(&client, &chat.id, 2);
    assert_eq!(assistant_text(&saved), "beforeafter");
    check_turn(&open, &saved);
}
