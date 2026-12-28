use std::path::{Path, PathBuf};
use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::TerminalId;
use protocol::terminal::{Numbering, RowNumber, TerminalExit, TerminalPicture, TerminalSize, Typed};
use protocol::worker::terminals::{
    RunningTerminal, ScreenChange, TerminalChange, TerminalRows, TerminalStart, TerminalTyped,
};
use rrpc::{Change, Delivery, FeedSource, Response, Source};
use tempfile::TempDir;
use tokio::time::{Instant, timeout};
use waiting::task::for_signal;

use crate::Timers;
use crate::terminals::Terminals;
use crate::terminals::shell::Screen;

pub(super) const SIZE: TerminalSize = TerminalSize { cols: 80, rows: 24 };
pub(super) const OPENED_AT_MS: i64 = 5;
/// The program that starts a terminal's shell, which these tests' own program, where the worker runs, isn't.
const PTY_STARTER: &str = env!("CARGO_BIN_FILE_SESSION_STARTER_session_starter");

pub(super) struct Worker {
    pub(super) terminals: Terminals,
    dir: TempDir,
}

impl Worker {
    pub(super) fn new() -> Self {
        Self::with(Timers::FOR_TESTS)
    }

    pub(super) fn with(timers: Timers) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let records = dir.path().join("records");
        std::fs::create_dir(&records).unwrap();
        Self { terminals: Terminals::new(records, PTY_STARTER.into(), timers), dir }
    }

    /// Each shell's worktree, and its home, so it reads no one's profile.
    pub(super) fn dir(&self) -> &Path {
        self.dir.path()
    }

    pub(super) fn records(&self) -> PathBuf {
        self.dir().join("records")
    }

    pub(super) async fn open(&self, terminal: &str) -> Shown {
        self.start(terminal, self.dir(), SIZE).await.unwrap();
        self.shown(terminal)
    }

    /// It's given terminal apps' variables, as a hub started from inside one has.
    pub(super) async fn start(&self, terminal: &str, cwd: &Path, size: TerminalSize) -> Result<(), ApiError> {
        let home = self.dir().to_string_lossy();
        let env = [
            ("SHELL", "/bin/sh"),
            ("HOME", &home),
            ("PORT", "55000"),
            ("TMUX", "/tmp/tmux-501/default,1,0"),
            ("GHOSTTY_RESOURCES_DIR", "/Applications/Ghostty.app/Contents/Resources/ghostty"),
        ];
        let env = env.map(|(name, value)| (name.to_owned(), value.to_owned())).into();
        let cwd = cwd.to_string_lossy().into_owned();
        let start = TerminalStart { terminal: terminal.into(), size, cwd, env, opened_at_ms: OPENED_AT_MS };
        self.terminals.start(start, Arc::new(crate::testing::given())).await
    }

    pub(super) fn shown(&self, terminal: &str) -> Shown {
        let screen = self.terminals.screen(&terminal.into()).unwrap();
        Shown { screen, pictures: Vec::new(), searched: (0, 0) }
    }

    pub(super) fn typed(&self, terminal: &str, typed: Typed) -> Result<(), ApiError> {
        self.terminals.typed(TerminalTyped { terminal: terminal.into(), typed })
    }

    pub(super) fn type_in(&self, terminal: &str, line: &str) {
        self.typed(terminal, Typed::Text { text: format!("{line}\r") }).unwrap();
    }

    pub(super) fn listed(&self) -> Listed {
        let feed = self.terminals.list().response().unwrap();
        let Response::Feed { initial, next: Some(source), .. } = feed else { panic!("the list isn't followed") };
        Listed { running: rrpc::decode(&initial).unwrap(), source }
    }

    /// In the numbering its rows are in now.
    pub(super) async fn numbering(&self, terminal: &str) -> Numbering {
        let (numbering, from) = (Numbering::new(u64::MAX), RowNumber::new(0));
        let asked = TerminalRows { terminal: terminal.into(), numbering, from, count: 1 };
        let told = self.terminals.rows(asked).await.unwrap();
        assert!(told.rows.is_empty(), "rows of a numbering it was never in: {told:?}");
        told.numbering
    }

    pub(super) async fn finish(self) {
        for_signal("every terminal to end", self.terminals.stop_all()).await.unwrap();
    }
}

/// The list as a hub follows it.
pub(super) struct Listed {
    pub(super) running: Vec<RunningTerminal>,
    source: Source,
}

impl Listed {
    pub(super) async fn next(&mut self) -> TerminalChange {
        let delivery = for_signal("a terminal to start or end", self.source.next()).await.unwrap();
        let Delivery::Value(change, _) = delivery else { panic!("the list began again") };
        rrpc::decode(&change).unwrap()
    }

    pub(super) async fn exit(&mut self) -> TerminalExit {
        loop {
            if let TerminalChange::Ended { exit, .. } = self.next().await {
                return exit;
            }
        }
    }
}

/// What a hub that reads a terminal's screen has been sent.
pub(super) struct Shown {
    screen: Screen,
    pub(super) pictures: Vec<(TerminalPicture, Instant)>,
    /// Where the waits so far found what they waited for among the lines of `pictures`: the frame, and the line in it
    /// after what was found.
    searched: (usize, usize),
}

impl Shown {
    /// Searches only after the line the last wait found.
    pub(super) async fn until(&mut self, text: &str) {
        self.until_line(|line| line.contains(text).then_some(())).await;
    }

    /// The number a program writes after `label`, at the end of a line, as a PID it echoed.
    pub(super) async fn until_pid(&mut self, label: &str) -> u32 {
        // The echo of what was typed has the label too, followed by what the shell works out.
        self.until_line(|line| line.rsplit_once(label)?.1.trim_end().parse().ok()).await
    }

    /// Searches each line once, so a flood's pictures aren't searched again for each frame that comes.
    async fn until_line<T>(&mut self, mut found: impl FnMut(&str) -> Option<T>) -> T {
        self.until_some(|shown| {
            let (mut frame, mut from) = shown.searched;
            while let Some((picture, _)) = shown.pictures.get(frame) {
                for (at, line) in lines(picture).iter().enumerate().skip(from) {
                    if let Some(found) = found(line) {
                        shown.searched = (frame, at + 1);
                        return Some(found);
                    }
                }
                (frame, from) = (frame + 1, 0);
            }
            shown.searched = (frame, 0);
            None
        })
        .await
    }

    pub(super) async fn until_pictures(&mut self, mut found: impl FnMut(&[(TerminalPicture, Instant)]) -> bool) {
        self.until_some(|shown| found(&shown.pictures).then_some(())).await;
    }

    async fn until_some<T>(&mut self, mut found: impl FnMut(&mut Self) -> Option<T>) -> T {
        timeout(waiting::LIMIT, async {
            loop {
                if let Some(found) = found(self) {
                    return found;
                }
                let next = self.next().await.expect("the terminal ended");
                self.pictures.push((next, Instant::now()));
            }
        })
        .await
        .unwrap_or_else(|_| {
            let shown: Vec<_> = self.pictures.iter().rev().take(3).map(|(picture, _)| lines(picture)).collect();
            panic!("what was waited for never came, after the newest pictures, newest first: {shown:?}")
        })
    }

    /// `None` once the shell has ended.
    pub(super) async fn next(&mut self) -> Option<TerminalPicture> {
        match self.screen.next().await.unwrap() {
            Change::Value { value: ScreenChange::Picture(picture), .. } => Some(picture),
            Change::Value { value: ScreenChange::Ended, .. } | Change::Progress(_) => None,
        }
    }

    pub(super) async fn until_ended(&mut self) {
        for_signal("the terminal's screen to end", async { while self.next().await.is_some() {} }).await;
    }

    /// Once another reader has taken its place.
    pub(super) async fn until_replaced(&mut self) {
        for_signal("the screen's last reader to be let go of", async { while self.screen.next().await.is_ok() {} })
            .await;
    }
}

pub(super) fn refused<T>(outcome: &Result<T, ApiError>, code: ErrorCode) -> bool {
    matches!(outcome, Err(error) if error.code == code)
}

pub(super) fn listed(terminal: &str) -> RunningTerminal {
    RunningTerminal { terminal: TerminalId::from(terminal), opened_at_ms: OPENED_AT_MS }
}

/// Each row that wraps joined to the next.
fn lines(picture: &TerminalPicture) -> Vec<String> {
    let mut lines = Vec::new();
    for run in &picture.rows {
        let mut line = String::new();
        for row in &run.rows {
            let row = row.row();
            line.extend(row.spans.iter().map(|span| span.text.as_str()));
            if !row.wraps {
                lines.push(std::mem::take(&mut line));
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
    }
    lines
}

/// The numbering and number of a row ending with `text`, which the shell's prompt can share, and the column `text`
/// starts at.
pub(super) fn row_of(pictures: &[(TerminalPicture, Instant)], text: &str) -> Option<(Numbering, RowNumber, u16)> {
    pictures.iter().rev().find_map(|(picture, _)| {
        picture.rows.iter().find_map(|run| {
            let texts =
                run.rows.iter().map(|row| row.row().spans.iter().map(|span| span.text.clone()).collect::<String>());
            let (number, row) = (run.from.get()..).zip(texts).find(|(_, row)| row.ends_with(text))?;
            let col = u16::try_from(row.chars().count() - text.chars().count()).unwrap();
            Some((picture.numbering, RowNumber::new(number), col))
        })
    })
}
