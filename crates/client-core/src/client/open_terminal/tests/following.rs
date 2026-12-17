use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use protocol::client::ClientRequest;
use protocol::client::terminals::{TerminalFit, TerminalTyped};
use protocol::terminal::{Key, KeyPress, Mods, PictureSending, TerminalPicture, TerminalSize, Typed};
use terminal_state::Mirror;

use super::super::following::*;
use super::super::given::Given;
use super::hub::{Watched, holding_watch, showing, showing_at, start_hub, watches};
use crate::client::SUBSCRIPTION_CAPACITY;
use crate::drawn::{Frame, Rgb};
use crate::stand_in_hub;
use crate::stand_in_hub::stops;

pub(super) const SIZE: TerminalSize = TerminalSize { cols: 80, rows: 24 };
const WAIT: Duration = Duration::from_secs(10);
const RED: Rgb = Rgb { r: 255, g: 0, b: 0 };
const BLUE: Rgb = Rgb { r: 0, g: 0, b: 255 };

fn key(typed: char) -> KeyPress {
    KeyPress { key: Key::Char(typed), mods: Mods::default(), text: Some(typed.to_string()), consumed: Mods::default() }
}

fn typed(typed: char) -> ClientRequest {
    ClientRequest::TerminalTyped(TerminalTyped { id: "t".into(), typed: Typed::Key(key(typed)) })
}

fn pictures(writes: &[&[u8]]) -> Vec<TerminalPicture> {
    pictures_at(SIZE, writes)
}

pub(super) fn pictures_at(size: TerminalSize, writes: &[&[u8]]) -> Vec<TerminalPicture> {
    let mut worker = Mirror::new(size).unwrap();
    let mut sending = PictureSending::default();
    let mut pictures = Vec::new();
    for written in writes {
        worker.write(written);
        let mut next = sending.next(worker.shown().unwrap(), |number| worker.history_row(number));
        while let Some(picture) = next {
            pictures.push(picture);
            next = sending.rest();
        }
    }
    pictures
}

fn text(frame: &Frame) -> Vec<String> {
    frame.rows.iter().map(|row| row.text()).collect()
}

fn frame_when(open: &OpenTerminal, what: &str, shows: impl Fn(&Frame) -> bool) -> Arc<Frame> {
    let deadline = Instant::now() + WAIT;
    loop {
        if let Some(frame) = open.take_frame()
            && shows(&frame)
        {
            return frame;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(open.changed().recv_timeout(left).is_ok(), "{what} never showed");
    }
}

fn until_ended(open: &OpenTerminal) {
    let deadline = Instant::now() + WAIT;
    while !open.ended() {
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(open.changed().recv_timeout(left).is_ok(), "it never ended");
    }
}

/// What's pressed goes to the hub, and the shell's end ends it.
#[test]
fn an_open_terminal_keeps_what_it_shows_for_a_view_to_draw() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("hub.sock");
    let asked =
        start_hub(&socket, false, |_| Some(Watched { pictures: pictures(&[b"$ ", b"ls\r\n", b"a.rs"]), exited: true }));
    let client = stand_in_hub::connect_at(&socket, "test").unwrap();

    let open = OpenTerminal::start(Some(&client), &"t".into());
    open.set_colors(RED, BLUE);
    let frame = frame_when(&open, "what came after the first picture", |frame| text(frame)[1] == "a.rs");
    open.key(key('x'));
    let room = TerminalSize { cols: 100, rows: 30 };
    open.fit(room);

    assert_eq!(text(&frame)[0], "$ ls");
    assert_eq!((frame.foreground, frame.background), (RED, BLUE));
    assert!(watches(&asked.recv_timeout(WAIT).unwrap()));
    assert_eq!(asked.recv_timeout(WAIT).unwrap(), typed('x'));
    let ClientRequest::TerminalFit(TerminalFit { size, .. }) = asked.recv_timeout(WAIT).unwrap() else {
        panic!("the view's room wasn't asked for")
    };
    assert_eq!((size.cols, size.rows), (room.cols, room.rows));
    until_ended(&open);
}

#[test]
fn closing_a_view_sends_its_resize_and_paste_first_without_waiting_for_replies() {
    let (show, held) = flume::bounded(1);
    let (client, asked) = holding_watch(held);
    let hub = crate::Hub::caught_up_on(&client);
    let open = hub.open_terminal(&"t".into());
    // The picture drains the key. Leave the next batch queued as if the terminal thread hadn't woken yet.
    open.follow.quietly(|held| held.given.give(Given::Key(key('x'))));
    show.send(()).unwrap();
    asked_until(&asked, "the first key", |request| *request == typed('x'));
    let room = TerminalSize { cols: 100, rows: 30 };
    open.follow.quietly(|held| {
        held.given.give(Given::Fit(room));
        held.given.give(Given::Paste("hello".into()));
    });
    let closing = open.close_shell(&hub);
    drop(open);

    let through_close =
        asked_until(&asked, "closing the tab", |request| matches!(request, ClientRequest::TerminalClose(_)));
    // The records' feed follows the hub and reads its agents on another thread, so its requests come at any point.
    let actions: Vec<_> = through_close
        .iter()
        .filter(|request| !matches!(request, ClientRequest::Subscribe(_) | ClientRequest::AgentList))
        .collect();
    let [ClientRequest::TerminalFit(fit), ClientRequest::TerminalTyped(paste), ClientRequest::TerminalClose(close)] =
        actions.as_slice()
    else {
        panic!("expected resize, paste and close, got {actions:?}")
    };
    assert_eq!(fit.size, room);
    assert_eq!(paste.typed, Typed::Paste { text: "hello".into() });
    assert_eq!(close.id.as_str(), "t");
    assert_eq!(closing.wait().unwrap().id, close.id);
    client.disconnect();
}

#[test]
fn a_lost_or_late_signal_never_closes_the_shell() {
    let (release, held) = flume::bounded(1);
    let (client, asked) = holding_watch(held);
    let hub = crate::Hub::caught_up_on(&client);
    let open = hub.open_terminal(&"t".into());

    let lost = open.close_shell(&hub);
    let finished = hub.commands().finished();
    assert!(finished.try_recv().is_err());
    open.follow.quietly(|held| drop(held.given.take()));
    finished.recv_timeout(WAIT).unwrap();
    assert!(matches!(lost.wait(), Err(crate::ClientError::Disconnected)));

    let late = open.close_shell_until(&hub, Instant::now());
    hub.commands().finished().recv_timeout(WAIT).unwrap();
    assert!(matches!(late.wait(), Err(crate::ClientError::Io(e)) if e.kind() == std::io::ErrorKind::TimedOut));

    release.send(()).unwrap();
    frame_when(&open, "the first screen", |_| true);
    open.key(key('x'));
    let after = asked_until(&asked, "the key", |request| *request == typed('x'));
    assert!(!after.iter().any(|request| matches!(request, ClientRequest::TerminalClose(_))));
}

/// Input queued at the handoff is dropped, even while the old connection is open, and input after it goes on the new
/// connection.
#[test]
fn a_terminal_carries_on_on_a_new_connection() {
    let dir = tempfile::tempdir().unwrap();
    let (first, second) = (dir.path().join("first.sock"), dir.path().join("second.sock"));
    let first_asked = start_hub(&first, false, |_| Some(showing(&[b"before"])));
    let second_asked = start_hub(&second, false, |_| Some(showing(&[b"after"])));
    let client = stand_in_hub::connect_at(&first, "test").unwrap();
    let open = OpenTerminal::start(Some(&client), &"t".into());
    frame_when(&open, "the first screen", |frame| text(frame)[0] == "before");

    let next = stand_in_hub::connect_at(&second, "test").unwrap();
    open.follow.quietly(|held| {
        held.given.give(Given::Key(key('w')));
        open.follow.reconnect(&next);
    });
    frame_when(&open, "the second screen", |frame| text(frame)[0] == "after");
    open.key(key('x'));

    let on_the_first = asked_until(&first_asked, "stopping the old watch", stops);
    assert!(watches(&second_asked.recv_timeout(WAIT).unwrap()));
    assert_eq!(second_asked.recv_timeout(WAIT).unwrap(), typed('x'), "not what was typed as it came");
    assert!(on_the_first.iter().all(|asked| !matches!(asked, ClientRequest::TerminalTyped(_))), "{on_the_first:?}");
}

#[test]
fn an_old_picture_does_not_send_input_queued_at_the_handoff() {
    let dir = tempfile::tempdir().unwrap();
    let (first, second) = (dir.path().join("first.sock"), dir.path().join("second.sock"));
    let ((watched, watch), (answer, answering)) = (flume::bounded(1), flume::bounded(1));
    let first_asked = start_hub(&first, false, move |_| {
        watched.send(()).unwrap();
        answering.recv_timeout(WAIT).unwrap();
        let history = "line\r\n".repeat(usize::from(SIZE.rows));
        Some(showing(&[history.as_bytes()]))
    });
    let _second_asked = start_hub(&second, false, |_| Some(showing(&[b"after"])));
    let client = stand_in_hub::connect_at(&first, "test").unwrap();
    let next = stand_in_hub::connect_at(&second, "test").unwrap();
    let open = OpenTerminal::start(Some(&client), &"t".into());
    watch.recv_timeout(WAIT).unwrap();

    // Hold the picture's request for history in the writer. Applying the picture takes the input queue after that.
    let writer = client.inner.writer.as_ref().unwrap().lock();
    let next_id = client.inner.next_id.load(Ordering::Relaxed);
    answer.send(()).unwrap();
    waiting::thread::until(WAIT, "the view never asked for history", || {
        client.inner.next_id.load(Ordering::Relaxed) != next_id
    });
    open.key(key('w'));
    open.follow.reconnect(&next);
    drop(writer);

    frame_when(&open, "the second screen", |frame| text(frame)[0] == "after");
    let on_the_first = asked_until(&first_asked, "stopping the old watch", stops);
    assert!(on_the_first.iter().all(|asked| !matches!(asked, ClientRequest::TerminalTyped(_))), "{on_the_first:?}");
}

#[test]
fn without_a_connection_the_held_history_scrolls_and_what_is_typed_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let (first, second) = (dir.path().join("first.sock"), dir.path().join("second.sock"));
    let lines = |lines: std::ops::Range<usize>| {
        lines.fold(String::new(), |mut text, line| {
            let _ = write!(text, "line {line}\r\n");
            text
        })
    };
    let (early, late) = (lines(0..20), lines(20..40));
    // The first picture, then the next after 17 rows have scrolled off, which the client holds.
    let _first_asked = start_hub(&first, true, move |_| Some(showing(&[early.as_bytes(), late.as_bytes()])));
    let second_asked = start_hub(&second, false, |_| Some(showing(&[b"after"])));
    let open = OpenTerminal::start(Some(&stand_in_hub::connect_at(&first, "test").unwrap()), &"t".into());
    frame_when(&open, "the screen", |frame| text(frame)[0] == "line 17");

    open.key(key('a'));
    waiting::thread::until(WAIT, "the hub never went", || !open.connected());
    open.wheel(-3);
    frame_when(&open, "the history", |frame| text(frame)[0] == "line 14");
    open.key(key('b'));
    // Taken in with nothing to send it on, so it goes back to the screen.
    frame_when(&open, "the screen again", |frame| text(frame)[0] == "line 17");
    // Typed as the next connection comes, so the thread hears of both at once.
    let next = stand_in_hub::connect_at(&second, "test").unwrap();
    open.follow.quietly(|held| {
        held.given.give(Given::Key(key('d')));
        open.follow.reconnect(&next);
    });
    frame_when(&open, "the second screen", |frame| text(frame)[0] == "after");
    open.key(key('c'));

    assert!(watches(&second_asked.recv_timeout(WAIT).unwrap()));
    assert_eq!(second_asked.recv_timeout(WAIT).unwrap(), typed('c'), "not what was typed while there was no hub");
}

/// The record goes as it does when the shell ended while there was no connection to hear it.
#[test]
fn a_terminal_whose_record_has_gone_has_ended() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("hub.sock");
    let _asked = start_hub(&socket, false, |_| None);
    let client = stand_in_hub::connect_at(&socket, "test").unwrap();

    let open = OpenTerminal::start(Some(&client), &"t".into());

    until_ended(&open);
    assert!(open.take_errors().is_empty(), "it isn't a failure to hear of");
}

/// Up to and with the first request `last` is true of, which comes after whatever was sent before it.
fn asked_until(
    asked: &flume::Receiver<ClientRequest>,
    what: &str,
    last: impl Fn(&ClientRequest) -> bool,
) -> Vec<ClientRequest> {
    let mut requests = Vec::new();
    loop {
        let request = asked.recv_timeout(WAIT).unwrap_or_else(|_| panic!("{what} never came"));
        let done = last(&request);
        requests.push(request);
        if done {
            return requests;
        }
    }
}

fn fits(requests: &[ClientRequest]) -> Vec<(u16, u16)> {
    let fit = |request: &ClientRequest| {
        if let ClientRequest::TerminalFit(TerminalFit { size, .. }) = request {
            Some((size.cols, size.rows))
        } else {
            None
        }
    };
    requests.iter().filter_map(fit).collect()
}

/// The view falls so far behind that the app's buffer fills, and it watches again on the same connection, keeping the
/// size another device gave the terminal meanwhile.
#[test]
fn only_a_new_connection_asks_for_the_views_size_again() {
    let dir = tempfile::tempdir().unwrap();
    let (first, second) = (dir.path().join("first.sock"), dir.path().join("second.sock"));
    let other = TerminalSize { cols: 60, rows: 12 };
    // More pictures than the buffer holds, then, on watching again, a picture at the size another device gave it.
    let flood: Vec<&[u8]> = std::iter::repeat_n(&b"."[..], SUBSCRIPTION_CAPACITY + SUBSCRIPTION_CAPACITY / 4).collect();
    let flooded = pictures(&flood);
    // The first watch is answered only once the test holds the view, so the flood comes while it's held.
    let ((tell_watched, heard_watched), (go, held_now)) = (flume::bounded(1), flume::bounded(1));
    let first_asked = start_hub(&first, false, move |watches| {
        if watches > 1 {
            return Some(showing_at(other, &[b"resized elsewhere"]));
        }
        tell_watched.send(()).unwrap();
        held_now.recv().unwrap();
        Some(Watched { pictures: flooded.clone(), exited: false })
    });
    let second_asked = start_hub(&second, false, move |_| Some(showing_at(other, &[b"after"])));
    let client = stand_in_hub::connect_at(&first, "test").unwrap();

    let open = OpenTerminal::start(Some(&client), &"t".into());
    heard_watched.recv_timeout(WAIT).unwrap();
    // The view is held, as a view that doesn't keep up is, until the buffer has filled.
    open.follow.quietly(|held| {
        held.given.give(Given::Fit(SIZE));
        go.send(()).unwrap();
        waiting::thread::until(WAIT, "the buffer never filled", || !client.inner.lagged.lock().is_empty());
    });
    frame_when(&open, "the picture on watching again", |frame| text(frame)[0] == "resized elsewhere");
    open.key(key('x'));

    let on_the_first = asked_until(&first_asked, "what was typed", |request| *request == typed('x'));
    assert_eq!(watches_and_stops(&on_the_first).0, 2, "{on_the_first:?}");
    assert_eq!(fits(&on_the_first), [], "it took the size back after falling behind");

    open.follow.reconnect(&stand_in_hub::connect_at(&second, "test").unwrap());
    frame_when(&open, "the picture on the new connection", |frame| text(frame)[0] == "after");
    open.key(key('y'));

    assert_eq!(
        fits(&asked_until(&second_asked, "what was typed", |request| *request == typed('y'))),
        [(SIZE.cols, SIZE.rows)]
    );
}

fn watches_and_stops(requests: &[ClientRequest]) -> (usize, usize) {
    let watches = requests.iter().filter(|request| watches(request)).count();
    let stops = requests.iter().filter(|request| stops(request)).count();
    (watches, stops)
}

/// One shown again sooner is never let go. Either way, room the view had meanwhile is asked for then, and nothing else
/// is.
#[test]
fn a_terminal_not_shown_for_as_long_as_it_waits_is_let_go_until_it_shows_again() {
    let room = TerminalSize { cols: 100, rows: 30 };
    for (wait, let_go) in [(Duration::ZERO, true), (Duration::from_secs(3600), false)] {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("hub.sock");
        let asked =
            start_hub(&socket, false, |watches| Some(showing(&[if watches == 1 { b"before" } else { b"after" }])));
        let open = OpenTerminal::letting_go_after(
            Some(&stand_in_hub::connect_at(&socket, "test").unwrap()),
            &"t".into(),
            wait,
        );
        open.fit(SIZE);
        frame_when(&open, "the first picture", |frame| text(frame)[0] == "before");

        open.set_shown(false);
        let mut requests = Vec::new();
        if let_go {
            requests.extend(asked_until(&asked, "letting it go", stops));
        }
        open.fit(room);
        open.set_shown(true);
        if let_go {
            frame_when(&open, "what the terminal shows now", |frame| text(frame)[0] == "after");
        }
        open.key(key('x'));
        requests.extend(asked_until(&asked, "what was typed", |request| *request == typed('x')));

        let expected = if let_go { (2, 1) } else { (1, 0) };
        assert_eq!(watches_and_stops(&requests), expected, "waiting {wait:?}: {requests:?}");
        assert_eq!(fits(&requests), [(room.cols, room.rows)], "waiting {wait:?}");
        assert!(open.shown());
    }
}
