//! The workspace owns the script and log. A chat gives them a place among its own rows.
use std::rc::Rc;

use client_core::transcript_log::TranscriptLog;
use client_ui::workspace_start::{Setup, SetupState, setup};
use gpui_kit::{App, Entity, SharedString};
use protocol::client::workspaces::RunningSetup;
use protocol::model::{SetupAttempt, SetupStatus};

use super::Transcript;

#[derive(Clone, Copy)]
pub enum SetupAction {
    ToggleLog,
    Skip(SetupAttempt),
    RunAgain,
}

#[derive(Clone, PartialEq, Eq)]
struct Line {
    state: SetupState,
    skip: Option<SetupAttempt>,
    log: Option<SharedString>,
}

impl Line {
    fn of(status: SetupStatus, shown: Option<RunningSetup>, log: Option<&SharedString>) -> Option<Self> {
        let (state, skip) = match status {
            SetupStatus::Running => match shown {
                None => (SetupState::Identifying, None),
                Some(at) if at.skipping => (SetupState::Skipping, None),
                Some(at) => (SetupState::Running, Some(at.attempt)),
            },
            SetupStatus::Failed { code: Some(_) } => (SetupState::Failed, None),
            SetupStatus::Failed { code: None } => (SetupState::Incomplete, None),
            SetupStatus::NotStarted | SetupStatus::Succeeded | SetupStatus::Unknown => return None,
        };
        Some(Self { state, skip, log: log.cloned() })
    }
}

type Press = Rc<dyn Fn(SetupAction, &mut App)>;

#[derive(Clone, Copy, Default)]
enum Anchor {
    #[default]
    Loading,
    FirstPrompt,
    Tail,
}

#[derive(Clone)]
pub(crate) struct SetupInChat {
    line: Line,
    press: Press,
    anchor: Anchor,
    pub(crate) row: usize,
}

impl SetupInChat {
    pub(crate) fn running(&self) -> bool {
        self.line.state.running()
    }

    pub(crate) fn controls(&self) -> Setup {
        let (toggle, act) = (self.press.clone(), self.press.clone());
        let skip = self.line.skip;
        let running = self.running();
        setup(self.line.state, self.line.log.clone())
            .on_toggle_log(move |_, _, cx| toggle(SetupAction::ToggleLog, cx))
            .on_action(move |_, _, cx| {
                if let Some(attempt) = skip {
                    act(SetupAction::Skip(attempt), cx);
                } else if !running {
                    act(SetupAction::RunAgain, cx);
                }
            })
    }

    /// A restore runs setup in a chat that already has replies. Keep its controls at the end.
    /// For a new chat, follow the first prompt from the waiting area into its settled row.
    fn position(&mut self, log: &TranscriptLog) -> usize {
        if !log.outline_ready() && !log.holds_every_event() {
            return log.row_count();
        }
        let first = log.prompt_lines().next().filter(|line| line.settled().is_some());
        if matches!(self.anchor, Anchor::Loading) {
            self.anchor = if self.running() && first.is_some() { Anchor::Tail } else { Anchor::FirstPrompt };
        }
        match (self.anchor, first) {
            (Anchor::FirstPrompt, Some(line)) => log.prompt_row(line),
            _ => log.row_count(),
        }
    }
}

impl Transcript {
    pub fn sync_setup(
        this: &Entity<Self>,
        status: SetupStatus,
        running: Option<RunningSetup>,
        log: Option<&SharedString>,
        press: impl Fn(SetupAction, &mut App) + 'static,
        cx: &mut App,
    ) {
        let line = Line::of(status, running, log);
        if this.read(cx).setup.as_ref().map(|s| &s.line) == line.as_ref() {
            return;
        }
        this.update(cx, |chat, cx| {
            let anchor = chat.setup.take().map_or_default(|old| {
                chat.list.out_of_date(old.row..old.row + 1);
                old.anchor
            });
            chat.setup = line.map(|line| {
                let mut placed = SetupInChat { line, press: Rc::new(press), anchor, row: 0 };
                placed.row = placed.position(&chat.log);
                chat.list.out_of_date(placed.row..placed.row + 1);
                placed
            });
            chat.follow_waits(cx);
            // The pane is drawing. Invalidate its cached child after this frame.
            let id = cx.entity_id();
            cx.defer(move |cx| cx.notify(id));
        });
    }

    pub(super) fn place_setup(&mut self) {
        let Some(setup) = &mut self.setup else { return };
        let row = setup.position(&self.log);
        if row != setup.row {
            self.list.out_of_date(setup.row..setup.row + 1);
            self.list.out_of_date(row..row + 1);
            setup.row = row;
        }
    }
}
