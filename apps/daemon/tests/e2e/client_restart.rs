#![cfg(test)]

use std::sync::atomic::{AtomicUsize, Ordering};

use client_core::{OpenSession, SubscriptionItem, View};
use protocol::client::{ClientRequest, Hello, subscriptions};
use protocol::event::{EventBody, SessionEvent};
use protocol::model::{ClientDevice, Seq, SessionStatus};
use protocol::tail::Tail;

use crate::support::{
    Follower, Gate, TestDaemon, assert_gapless, assistant_text, is_alive, wait_for_status, wait_for_turn_end,
    wait_for_turn_end_while_progressing, wait_until,
};

#[test]
fn work_continues_with_no_client_and_a_new_client_catches_up_with_no_gaps() {
    let daemon = TestDaemon::start();
    // The reply goes on until this exists, so it's still streaming once the client has gone.
    let done = daemon.path("done");
    let (session_id, seen, agent_pid) = {
        let client = daemon.client();
        let (_, session) = daemon.workspace(&client);
        let script = format!("slow-until:{}:chunk; say:after the client left", done.display());
        client.session_prompt(&session.id, &script, None).unwrap();
        let subscription = client.follow_session(&session.id, Seq::new(1)).unwrap();
        let mut follower = Follower::default();
        follower.drain_until(&subscription, "streaming text", |f| f.tail_text().contains("chunk3"));
        let agent_pid = follower
            .events
            .iter()
            .find_map(|e| match &e.body {
                EventBody::AgentStarted { pid, .. } => Some(*pid),
                _ => None,
            })
            .unwrap();
        (session.id, follower.events.len() as u64, agent_pid)
        // The client disconnects here, mid-turn.
    };
    let watcher = daemon.client();
    wait_until("the hub to see the client leave", || watcher.hub_status().unwrap().clients == 1);
    assert_eq!(test_hub::listed_session(&watcher, &session_id).status, SessionStatus::Running);
    assert!(is_alive(agent_pid), "the agent must outlive its client");
    std::fs::write(&done, "").unwrap();

    let client = daemon.client();
    let events = wait_for_turn_end(&client, &session_id, 1);
    assert_gapless(&events);
    assert!(assistant_text(&events).contains("after the client left"), "the agent went on with nobody attached");

    let subscription = client.follow_session(&session_id, Seq::new(seen + 1)).unwrap();
    let mut follower = Follower::default();
    let total = events.len();
    follower.drain_until(&subscription, "the rest of the log", |f| f.events.len() as u64 + seen >= total as u64);
    assert_eq!(follower.events.first().unwrap().seq, Seq::new(seen + 1));
    let mut stitched: Vec<u64> = (1..=seen).collect();
    stitched.extend(follower.events.iter().map(|e| e.seq.get()));
    assert_eq!(stitched, (1..=total as u64).collect::<Vec<_>>());

    client.session_prompt(&session_id, "say:still here", None).unwrap();
    let events = wait_for_turn_end(&client, &session_id, 2);
    assert!(assistant_text(&events).ends_with("still here"));
    assert!(!events.iter().skip(total).any(|e| matches!(e.body, EventBody::AgentStarted { .. })));
}

#[test]
fn every_chunk_reaches_the_tail_exactly_once_while_streaming() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    let streaming = Gate::new(&daemon, "streaming");
    client.session_prompt(&session.id, &format!("slow-until:{streaming}:x"), None).unwrap();
    let subscription = client.follow_session(&session.id, Seq::new(1)).unwrap();
    let mut follower = Follower::default();
    follower.drain_until(&subscription, "a chunk after the first", |f| f.tail_text().contains("x1 "));
    streaming.open();
    wait_for_turn_end(&client, &session.id, 1);

    let sent = std::fs::read_to_string(format!("{streaming}.said")).unwrap().lines().count();
    let every_chunk = Vec::from_iter((0..sent).map(|i| format!("x{i} "))).concat();
    let last = format!("x{} ", sent - 1);
    follower.drain_until(&subscription, "the last chunk", |f| f.tail_text().contains(&last));
    assert_eq!(follower.tail_text(), every_chunk);
}

#[test]
fn clients_attaching_during_a_burst_never_see_a_chunk_twice_or_miss_one() {
    // Each attach is one chance to catch a race, and the attaches go up with the chunks rather than with time.
    const CHUNKS: u32 = 40_000;
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    let expected: String = (0..CHUNKS).map(|i| i.to_string() + " ").collect();
    let clients = Vec::from_fn(4, |_| daemon.client());

    // A chunk could land both in a client's snapshot and in the live stream after it, or in neither, so a client's
    // tail must always be an exact prefix of the text being written.
    let furthest = AtomicUsize::new(0);
    let (stop, stopped) = flume::bounded::<()>(0);
    let (snapshots_mid_stream, attaches) = std::thread::scope(|scope| {
        let stop = stop;
        let attachers: Vec<_> = clients
            .iter()
            .map(|attacher| scope.spawn(|| attach_during_burst(attacher, &session.id, &expected, &furthest, &stopped)))
            .collect();
        client.session_prompt(&session.id, &format!("burst:{CHUNKS}"), None).unwrap();
        let events = wait_for_turn_end_while_progressing(&client, &session.id, 1, || furthest.load(Ordering::Relaxed));
        assert_eq!(assistant_text(&events), expected, "the durable message is the whole text");
        drop(stop);
        attachers
            .into_iter()
            .map(|attacher| attacher.join().unwrap())
            .fold((0, 0), |totals, one| (totals.0 + one.0, totals.1 + one.1))
    });
    // Otherwise this test proved nothing.
    assert!(snapshots_mid_stream >= 10, "only {snapshots_mid_stream} of {attaches} attaches landed mid-stream");
}

fn attach_during_burst(
    client: &client_core::Connection,
    session_id: &protocol::model::SessionId,
    expected: &str,
    furthest: &AtomicUsize,
    stopped: &flume::Receiver<()>,
) -> (u32, u32) {
    let mut snapshots_mid_stream = 0u32;
    let mut attaches = 0u32;
    while !stopped.is_disconnected() {
        let subscription = client.follow_session(session_id, Seq::new(1)).unwrap();
        attaches += 1;
        let mut tail = Tail::default();
        for _ in 0..50 {
            let next = flume::Selector::new()
                .recv(&subscription.items, Some)
                .recv(stopped, |_| None)
                .wait_timeout(waiting::LIMIT)
                .expect("timed out waiting for streaming item or turn end");
            let Some(item) = next else { break };
            let item = item.expect("lost the hub");
            let turn_ended = matches!(
                &item,
                SubscriptionItem::Event(event) if matches!(event.body, EventBody::TurnEnded { .. })
            );
            match item {
                SubscriptionItem::Delta(delta) => tail.apply(&delta),
                SubscriptionItem::Tail(snapshot) => {
                    snapshots_mid_stream += u32::from(!snapshot.is_empty());
                    tail = snapshot;
                }
                SubscriptionItem::Event(event) => tail.on_event(event.seq, event.run, &event.body),
                SubscriptionItem::Notice(_)
                | SubscriptionItem::Listed(_)
                | SubscriptionItem::Terminal(_)
                | SubscriptionItem::TerminalPicture(_) => {}
            }
            if turn_ended {
                break;
            }
        }
        let held: String = tail.messages.iter().flat_map(|m| &m.blocks).map(|b| b.text.as_str()).collect();
        assert!(
            expected.starts_with(&held),
            "tail diverged after {} of {} bytes",
            common_prefix(expected, &held),
            held.len()
        );
        furthest.fetch_max(held.len(), Ordering::Relaxed);
    }
    (snapshots_mid_stream, attaches)
}

fn common_prefix(a: &str, b: &str) -> usize {
    a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count()
}

#[test]
fn a_client_that_stalled_during_a_message_ends_with_nothing_left_in_its_tail() {
    use std::io::Write;

    use protocol::client::ClientFrame;
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);

    // A client that subscribes, then doesn't read what the hub sends until everything has finished.
    let (reader, mut writer, _open) = local_hub::dial(daemon.runtime(), &daemon.paths()).unwrap().into_parts();
    let requests = [
        ClientRequest::Hello(Hello {
            client_7_companion: false,
            durable_retries_v1: false,
            streams: false,
            protocol_version: protocol::client::CLIENT_PROTOCOL_VERSION,
            client: "stalled".into(),
            oldest_protocol_version: None,
            device: Some(ClientDevice { id: "stalled".into(), name: "stalled".into() }),
        }),
        ClientRequest::Subscribe(subscriptions::Subscribe {
            stop: Vec::new(),
            start: vec![subscriptions::Subscription::new(
                7,
                subscriptions::Subject::Session {
                    id: session.id.clone(),
                    from: Some(subscriptions::LogFrom::Seq { seq: Seq::new(1) }),
                },
            )],
        }),
    ];
    for (id, request) in requests.into_iter().enumerate() {
        writer.write_all(&protocol::frame::encode(&ClientFrame { id: id as u64, request }).unwrap()).unwrap();
    }
    // An event read ahead of the deltas before it would let them land after the agent's exit, and nothing would clear
    // them. The first message is longer than the 1.25 MB a QUIC stream takes before its reader reads, so the hub waits
    // on this client from there, and the short ones after it overflow the connection's queue without overflowing the
    // live buffer, which would resync instead.
    let mut script = vec![format!("whole:{}", "x".repeat(3 << 19))];
    script.extend((0..500).map(|i| format!("say:message {i}")));
    script.extend(["partial:cut off".to_string(), "crash:3".to_string()]);
    client.session_prompt(&session.id, &script.join("; "), None).unwrap();
    wait_for_status(&client, &session.id, SessionStatus::Interrupted);

    // Read through the agent's exit first, then append a harmless event (which leaves `tail` untouched) as a causal
    // fence: once `AgentExited` has been sent, `pump` has advanced past every earlier `Appended` seq, so the fence
    // event cannot be sent ahead of any buggy late deltas still queued in `live`.
    let (ended, tail) = read_until_fence(&crate::support::read_frames(reader), &mut writer, &session.id);
    assert!(ended, "the client should have read through the agent's exit");
    assert!(tail.is_empty(), "stale partial text would stay on screen: {} message(s)", tail.messages.len());
}

fn read_until_fence(
    frames: &std::sync::mpsc::Receiver<protocol::client::HubFrame>,
    writer: &mut impl std::io::Write,
    session_id: &protocol::model::SessionId,
) -> (bool, Tail) {
    use protocol::client::{ClientFrame, HubFrame};

    let mut tail = Tail::default();
    let mut ended = false;
    loop {
        let frame = frames.recv_timeout(waiting::LIMIT).expect("the stalled client never reached the fence event");
        match frame {
            HubFrame::Event { event, .. } => {
                if matches!(event.body, EventBody::ConversationStarted { .. }) {
                    return (ended, tail);
                }
                if matches!(event.body, EventBody::AgentExited { .. }) && !ended {
                    ended = true;
                    let fence = ClientRequest::SessionConversationStart(
                        protocol::client::conversation::SessionConversationStart { id: session_id.clone() },
                    );
                    writer
                        .write_all(&protocol::frame::encode(&ClientFrame { id: 2, request: fence }).unwrap())
                        .unwrap();
                }
                tail.on_event(event.seq, event.run, &event.body);
            }
            HubFrame::Delta { delta, .. } => tail.apply(&delta),
            HubFrame::Tail { tail: snapshot, .. } => tail = snapshot,
            HubFrame::Reply { .. }
            | HubFrame::Notice { .. }
            | HubFrame::Terminal { .. }
            | HubFrame::TerminalPicture { .. }
            | HubFrame::Listed { .. } => {}
        }
    }
}

fn check_turn(open: &OpenSession, saved: &[SessionEvent]) {
    let document = open.document();
    wait_until("the complete transcript through the turn end", || {
        open.read(|log| log.complete() && log.through() >= saved.last().unwrap().seq)
    });
    let events = open.read(|log| {
        assert!(!log.earlier() && !log.later());
        log.loaded_items().iter().map(|item| item.event(&document)).collect::<Vec<_>>()
    });
    let prompts = |events: &[SessionEvent]| {
        events.iter().filter(|e| matches!(e.body, EventBody::UserPrompt { .. })).map(|e| e.seq).collect::<Vec<_>>()
    };
    assert_eq!(prompts(&events), prompts(saved));
    assert_eq!(assistant_text(&events), assistant_text(saved));
}

#[test]
fn an_open_session_carries_on_from_where_it_got_to_on_a_new_connection() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    let hub = daemon.hub();
    let open = hub.hub().open_transcript(&session, View::Own);
    client.session_prompt(&session.id, "say:before", None).unwrap();
    check_turn(&open, &wait_for_turn_end(&client, &session.id, 1));

    drop(client);
    daemon.kill_hub();
    daemon.start_hub();
    let client = daemon.client();
    client.session_prompt(&session.id, "say:after", None).unwrap();

    let saved = wait_for_turn_end(&client, &session.id, 2);
    assert_eq!(assistant_text(&saved), "beforeafter");
    check_turn(&open, &saved);
}
