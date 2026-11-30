//! What an open terminal does, on a stand-in hub.

use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use super::super::following::*;
use super::super::given::Given;
use super::super::window::{Pointer, SelectBy};
use super::hub::{Watched, showing, showing_at, start_hub, watches};
use crate::client::{Connection, SUBSCRIPTION_CAPACITY};
use crate::drawn::{Frame, Rgb};
use crate::stand_in_hub::stops;
use protocol::client::ClientRequest;
use protocol::client::terminals::{TerminalFit, TerminalTyped};
use protocol::terminal::{Key, KeyPress, Mods, PictureSending, TerminalPicture, TerminalSize, Typed};
use terminal_state::Mirror;

pub(super) const SIZE: TerminalSize = TerminalSize { cols: 80, rows: 24 };
const WAIT: Duration = Duration::from_secs(10);
const RED: Rgb = Rgb { r: 255, g: 0, b: 0 };
const BLUE: Rgb = Rgb { r: 0, g: 0, b: 255 };

/// The key that types `typed`, with nothing held.
fn key(typed: char) -> KeyPress {
    KeyPress { key: Key::Char(typed), mods: Mods::default(), text: Some(typed.to_string()), consumed: Mods::default() }
}

fn typed(typed: char) -> ClientRequest {
    ClientRequest::TerminalTyped(TerminalTyped { id: "t".into(), typed: Typed::Key(key(typed)) })
}

/// The pictures a worker sends of a terminal that's written each of `writes` in turn, one after each.
fn pictures(writes: &[&[u8]]) -> Vec<TerminalPicture> {
    pictures_at(SIZE, writes)
}

/// As [`pictures`], of a terminal of `size`.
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

/// The first frame a view of `open` takes for which `shows` is true, taking each as it comes.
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

/// Until its shell has ended.
fn until_ended(open: &OpenTerminal) {
    let deadline = Instant::now() + WAIT;
    while !open.ended() {
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(open.changed().recv_timeout(left).is_ok(), "it never ended");
    }
}

/// A view takes what the terminal shows, then what comes after, in its own colours, and what's pressed goes to the
/// hub, for the worker to turn into what the program reads. The shell's end ends it.
#[test]
fn an_open_terminal_keeps_what_it_shows_for_a_view_to_draw() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("hub.sock");
    let asked =
        start_hub(&socket, false, |_| Some(Watched { pictures: pictures(&[b"$ ", b"ls\r\n", b"a.rs"]), exited: true }));
    let client = Connection::connect(&socket, "test").unwrap();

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

/// A terminal starts again from a picture on the new connection. It drops input queued at the handoff, even while
/// the old connection is open, and sends input after the handoff on the new connection.
#[test]
fn a_terminal_carries_on_on_a_new_connection() {
    let dir = tempfile::tempdir().unwrap();
    let (first, second) = (dir.path().join("first.sock"), dir.path().join("second.sock"));
    let first_asked = start_hub(&first, false, |_| Some(showing(&[b"before"])));
    let second_asked = start_hub(&second, false, |_| Some(showing(&[b"after"])));
    let client = Connection::connect(&first, "test").unwrap();
    let open = OpenTerminal::start(Some(&client), &"t".into());
    frame_when(&open, "the first screen", |frame| text(frame)[0] == "before");

    let next = Connection::connect(&second, "test").unwrap();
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

/// An old picture already being applied when a new connection comes also drops input queued at the handoff.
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
    let client = Connection::connect(&first, "test").unwrap();
    let next = Connection::connect(&second, "test").unwrap();
    let open = OpenTerminal::start(Some(&client), &"t".into());
    watch.recv_timeout(WAIT).unwrap();

    // Hold the picture's request for history in the writer. Applying the picture takes the input queue after that.
    let writer = client.inner.writer.lock();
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

/// The view scrolls through the rows it holds with no connection, but what's typed then is dropped, rather than sent
/// once there's a connection again, as typing over one that's gone is.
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
    let open = OpenTerminal::start(Some(&Connection::connect(&first, "test").unwrap()), &"t".into());
    frame_when(&open, "the screen", |frame| text(frame)[0] == "line 17");

    open.key(key('a'));
    waiting::thread::until(WAIT, "the hub never went", || !open.connected());
    open.wheel(-3);
    frame_when(&open, "the history", |frame| text(frame)[0] == "line 14");
    open.key(key('b'));
    // Taken in with nothing to send it on, so it goes back to the screen.
    frame_when(&open, "the screen again", |frame| text(frame)[0] == "line 17");
    // Typed as the next connection comes, so the thread hears of both at once.
    let next = Connection::connect(&second, "test").unwrap();
    open.follow.quietly(|held| {
        held.given.give(Given::Key(key('d')));
        open.follow.reconnect(&next);
    });
    frame_when(&open, "the second screen", |frame| text(frame)[0] == "after");
    open.key(key('c'));

    assert!(watches(&second_asked.recv_timeout(WAIT).unwrap()));
    assert_eq!(second_asked.recv_timeout(WAIT).unwrap(), typed('c'), "not what was typed while there was no hub");
}

/// As one does that ended while there was no connection to hear it, which a view has to hear of to say so.
#[test]
fn a_terminal_whose_record_has_gone_has_ended() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("hub.sock");
    let _asked = start_hub(&socket, false, |_| None);
    let client = Connection::connect(&socket, "test").unwrap();

    let open = OpenTerminal::start(Some(&client), &"t".into());

    until_ended(&open);
    assert!(open.take_errors().is_empty(), "it isn't a failure to hear of");
}

/// Through the hub, as the app does it: rows a turn of the wheel scrolls back to are fetched and drawn, on the thread
/// that waits for replies, and what's selected is copied as the worker copies it.
#[test]
fn rows_scrolled_back_to_are_fetched_and_what_is_selected_is_copied() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("hub");
    let mut world = crate::fake_hub::World::default();
    let repo = world.repo("aspen");
    let workspace = world.workspace(&repo, "elm");
    let lines = (0..100).fold(String::new(), |mut text, line| {
        let _ = write!(text, "line {line}\r\n");
        text
    });
    let id = world.terminal(&workspace, SIZE, lines.as_bytes());
    let _serving = crate::fake_hub::serve(&socket, world);
    let client = Connection::connect(&socket, "test").unwrap();
    let open = OpenTerminal::start(Some(&client), &id);
    frame_when(&open, "the screen", |frame| text(frame)[0] == "line 77");

    open.wheel(-60);
    frame_when(&open, "the history", |frame| text(frame)[0] == "line 17");
    open.press(Pointer { col: 0.1, row: 1.5 }, SelectBy::Cells);
    open.drag(Pointer { col: 6.9, row: 2.5 });
    open.release();
    let copied = open.selected_text().recv_timeout(WAIT);
    // A copy asked at once after a double click, before the word's ends have come, waits for them.
    open.press(Pointer { col: 1.5, row: 3.5 }, SelectBy::Words);
    open.release();
    let double_clicked = open.selected_text().recv_timeout(WAIT);

    assert_eq!(copied.as_deref(), Ok("line 18\nline 19"));
    assert_eq!(double_clicked.as_deref(), Ok("line"));
}

/// What `asked` is sent up to and with the first request `last` is true of, such as what's typed, which comes after
/// whatever was sent before it on the connection.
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

/// The sizes asked for among `requests`.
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

/// A view that falls so far behind that the app's own buffer of what the hub sends fills watches again on the same
/// connection, and keeps the size another device gave the terminal meanwhile, so the two don't take it from each
/// other. On a new connection it asks for its own size again.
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
    let client = Connection::connect(&first, "test").unwrap();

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

    open.follow.reconnect(&Connection::connect(&second, "test").unwrap());
    frame_when(&open, "the picture on the new connection", |frame| text(frame)[0] == "after");
    open.key(key('y'));

    assert_eq!(
        fits(&asked_until(&second_asked, "what was typed", |request| *request == typed('y'))),
        [(SIZE.cols, SIZE.rows)]
    );
}

/// How many of `requests` are watches, and how many stop a subscription.
fn watches_and_stops(requests: &[ClientRequest]) -> (usize, usize) {
    let watches = requests.iter().filter(|request| watches(request)).count();
    let stops = requests.iter().filter(|request| stops(request)).count();
    (watches, stops)
}

/// A terminal no view shows for as long as it waits is let go, so the hub sends it nothing, and once it's shown again
/// it watches again, and shows what the terminal shows now. One shown again sooner is never let go. Either way, room the
/// view had meanwhile is asked for then, and nothing else is.
#[test]
fn a_terminal_not_shown_for_as_long_as_it_waits_is_let_go_until_it_shows_again() {
    let room = TerminalSize { cols: 100, rows: 30 };
    for (wait, let_go) in [(Duration::ZERO, true), (Duration::from_secs(3600), false)] {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("hub.sock");
        let asked =
            start_hub(&socket, false, |watches| Some(showing(&[if watches == 1 { b"before" } else { b"after" }])));
        let open =
            OpenTerminal::letting_go_after(Some(&Connection::connect(&socket, "test").unwrap()), &"t".into(), wait);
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
