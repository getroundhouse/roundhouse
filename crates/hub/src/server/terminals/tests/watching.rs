use std::sync::Arc;

use protocol::client::subscriptions::{Subject, Subscribe, Subscription};
use protocol::client::{ClientRequest, HubFrame, Request};
use protocol::terminal::{
    Numbering, PictureSending, RowJson, RowNumber, ScreenState, Shown, TerminalExit, TerminalPicture, TerminalRow,
    TerminalSize, TerminalUpdate,
};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use waiting::task::for_signal;

use super::super::watching::Watching;
use super::stand_in::{Connected, settled};
use crate::hub::{Followed, Following, Hub, TerminalWorker};
use crate::server::Outgoing;

const CLEAR: &str = "\x1b[2J\x1b[H";

fn rows(picture: &TerminalPicture) -> Vec<String> {
    let text = |row: &RowJson| row.row().spans.iter().map(|span| span.text.as_str()).collect::<String>();
    picture.rows.iter().flat_map(|run| run.rows.iter().map(text)).collect()
}

fn says(picture: &TerminalPicture, text: &str) -> bool {
    rows(picture).iter().any(|row| row == text)
}

struct Viewer {
    watching: JoinHandle<()>,
    following: Following,
    sent: mpsc::Receiver<Outgoing>,
}

impl Viewer {
    fn watch(hub: &Arc<Hub>) -> Self {
        let watcher = hub.terminal_watch(&"t".into()).unwrap();
        let (frames, sent) = mpsc::channel(1024);
        let watching = tokio::spawn(Watching { subscription_id: 5, frames }.watch(watcher));
        Self { watching, following: hub.follow([Followed::Terminal("t".into())]), sent }
    }

    async fn next(&mut self) -> HubFrame {
        for_signal("a frame", self.sent.recv()).await.expect("the watching to go on").frame
    }

    async fn picture(&mut self) -> TerminalPicture {
        let frame = self.next().await;
        let HubFrame::TerminalPicture { subscription_id: 5, picture } = frame else {
            panic!("not a picture: {frame:?}")
        };
        picture
    }

    /// The first picture with `text` as a row.
    async fn until(&mut self, text: &str) -> TerminalPicture {
        loop {
            let picture = self.picture().await;
            if says(&picture, text) {
                return picture;
            }
        }
    }

    /// Whatever it shows meanwhile. Its task ends with it.
    async fn exit(mut self) -> TerminalExit {
        let exit = loop {
            if let HubFrame::Terminal { subscription_id: 5, update: TerminalUpdate::Exited(exit) } = self.next().await {
                break exit;
            }
        };
        for_signal("the watching to end", self.watching).await.unwrap();
        exit
    }

    async fn stop(self) {
        self.watching.abort();
        let _ = self.watching.await;
        drop(self.following);
    }
}

#[tokio::test]
async fn a_client_watching_is_sent_the_screen_whole_and_then_only_what_changes() {
    let dir = tempfile::tempdir().unwrap();
    let worker = TerminalWorker::with_terminal(dir.path()).await;
    worker.writes("one");
    let mut viewer = Viewer::watch(&worker.hub);

    let whole = viewer.picture().await;
    worker.writes("\r\ntwo");
    let changed = viewer.until("two").await;

    assert!(whole.whole && whole.fresh && says(&whole, "one"), "{whole:?}");
    assert_eq!(rows(&whole).len(), 24);
    assert!(changed.whole && !changed.fresh && !says(&changed, "one"), "{changed:?}");
    assert!(rows(&changed).len() < 24, "{changed:?}");
}

/// One that begins while another watches is sent the hub's copy. Once all have stopped, the worker doesn't keep that
/// up, so the hub lets go of it.
#[tokio::test]
async fn a_client_is_sent_the_copy_others_watch_but_never_one_nobody_did() {
    let dir = tempfile::tempdir().unwrap();
    let worker = TerminalWorker::with_terminal(dir.path()).await;
    worker.writes("old");
    let mut first = Viewer::watch(&worker.hub);
    first.until("old").await;

    let mut second = Viewer::watch(&worker.hub);
    let copy = second.picture().await;
    first.stop().await;
    second.stop().await;
    worker.writes(&format!("{CLEAR}new"));
    let later = Viewer::watch(&worker.hub).picture().await;

    assert!(copy.whole && copy.fresh && says(&copy, "old"), "{copy:?}");
    assert!(later.fresh && says(&later, "new") && !says(&later, "old"), "{later:?}");
}

#[tokio::test]
async fn a_slow_client_is_sent_one_frame_at_a_time_and_then_the_newest() {
    let dir = tempfile::tempdir().unwrap();
    let worker = TerminalWorker::with_terminal(dir.path()).await;
    let mut viewer = Viewer::watch(&worker.hub);
    tokio::time::pause();
    settled().await;

    for n in 0..20 {
        worker.writes(&format!("{CLEAR}{n}"));
        settled().await;
    }
    let queued = viewer.sent.len();
    viewer.picture().await;
    let newest = viewer.picture().await;
    settled().await;

    assert_eq!(queued, 1);
    assert!(says(&newest, "19"), "{newest:?}");
    assert_eq!(viewer.sent.len(), 0, "something of what came between");
}

#[tokio::test]
async fn a_reply_to_a_slow_client_waits_behind_little_of_a_watched_terminal() {
    let dir = tempfile::tempdir().unwrap();
    let worker = TerminalWorker::with_terminal(dir.path()).await;
    let mut connected = Connected::to(&worker.hub, 1024).await;
    tokio::time::pause();
    let watch = Subscribe { stop: Vec::new(), start: vec![Subscription::new(7, Subject::Terminal { id: "t".into() })] };
    connected.send(1, watch.into_request()).await;

    for n in 0..50 {
        let screen: Vec<String> = (0..24).map(|row| format!("{n} {row} {}", "x".repeat(60))).collect();
        worker.writes(&format!("{CLEAR}{}", screen.join("\r\n")));
        settled().await;
    }
    connected.send(2, ClientRequest::HubStatus).await;
    settled().await;

    let mut before = 0;
    loop {
        let frame = connected.next().await;
        if matches!(frame, HubFrame::Reply { id: 2, .. }) {
            break;
        }
        before += usize::from(matches!(frame, HubFrame::TerminalPicture { .. }));
    }
    assert!(before <= 3, "{before} frames of pictures came first");
}

#[tokio::test]
async fn a_client_watching_is_sent_what_the_shell_last_showed_and_then_its_end() {
    let dir = tempfile::tempdir().unwrap();
    let worker = TerminalWorker::with_terminal(dir.path()).await;
    let mut viewer = Viewer::watch(&worker.hub);
    viewer.picture().await;

    worker.writes("last");
    worker.exits(3);

    viewer.until("last").await;
    assert_eq!(viewer.exit().await, TerminalExit { code: Some(3) });
}

#[tokio::test]
async fn a_client_watching_hears_its_shell_end_with_its_worker() {
    let dir = tempfile::tempdir().unwrap();
    let worker = TerminalWorker::with_terminal(dir.path()).await;
    let mut viewer = Viewer::watch(&worker.hub);
    viewer.picture().await;

    worker.worker.hang_up();
    worker.hub.terminals_lost(&"w".into()).await;

    assert_eq!(viewer.exit().await, TerminalExit { code: None });
}

#[tokio::test]
async fn a_client_watching_is_sent_what_its_shell_showed_while_its_worker_was_away() {
    let dir = tempfile::tempdir().unwrap();
    let worker = TerminalWorker::with_terminal(dir.path()).await;
    let mut viewer = Viewer::watch(&worker.hub);
    viewer.picture().await;

    worker.loses_its_connection().await;
    worker.writes("meanwhile");
    worker.worker.dial_again().await;

    viewer.until("meanwhile").await;
}

#[tokio::test]
async fn a_picture_the_hub_couldnt_take_in_has_the_screen_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let worker = TerminalWorker::with_terminal(dir.path()).await;
    worker.writes("shown");
    let mut viewer = Viewer::watch(&worker.hub);
    viewer.until("shown").await;

    let shown = |text: &str| Shown {
        numbering: Numbering::new(9),
        size: TerminalSize { cols: 80, rows: 2 },
        top: RowNumber::new(200),
        first: RowNumber::new(100),
        rows: vec![RowJson::new(&TerminalRow::default()).unwrap(), row(text)],
        cursor: None,
        state: ScreenState::default(),
    };
    let mut sending = PictureSending::default();
    let _ = sending.next(shown("a"), |_| None);
    let lacking = sending.next(shown("b"), |_| None).unwrap();
    worker.worker.show_terminal_picture(&"t".into(), lacking).unwrap();
    worker.writes("\r\nafter");
    let after = viewer.until("after").await;

    assert_eq!(after.numbering, Numbering::new(0), "{after:?}");
}

fn row(text: &str) -> RowJson {
    let spans = vec![protocol::terminal::Span { text: text.into(), ..protocol::terminal::Span::default() }];
    RowJson::new(&TerminalRow { spans, ..TerminalRow::default() }).unwrap()
}
