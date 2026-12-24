//! A timetable changes from the first train of the day to the next one still running.

use gpui_kit::px;
use protocol::event::EventBody;
use protocol::model::{
    CommentId, CommentRange, CommitId, DiffComment, DiffSide, FileContents, GitDiff, LineSpan, Rev, SessionStatus,
    WorktreeFiles,
};
use test_hub::TestHub;
use test_hub::events::text;

use super::super::frame::{COMPOSER, FILE};
use super::super::patch;
use super::common::SELECT;
use super::{Screen, Step, worlds};

const PATH: &str = "src/model.rs";
const QUESTION: &str = "If two trains leave at the same time, which one do we show?";
const OPEN: Step = Step::OpenFile(PATH);
const SOURCE: Step = Step::Click("show-current-file");
const SHOWN: Step = Step::FileShown(PATH);
const SPLIT: Step = Step::Click("diff-split");
const WIDE: Step = Step::WindowWidth(px(1620.0));
const AWAY: Step = Step::MoveAway;
const TYPE: Step = Step::Type(QUESTION);
const READY: Step = Step::WaitFor("comment-draft");
const START: (DiffSide, u32) = (DiffSide::New, 23);
const END: (DiffSide, u32) = (DiffSide::New, 27);
const OLD_START: (DiffSide, u32) = (DiffSide::Old, 23);
const MARK: Step = Step::CommentLines { from: START, to: END, dragging: false };

const fn tab(name: &'static str, hub: fn() -> TestHub, steps: &'static [Step]) -> Screen {
    Screen { name, hub: Some(hub), frame: FILE, steps }
}

pub(super) const EXAMPLES: &[Screen] =
    &[tab("range-selection", example, &[SELECT, OPEN, SOURCE, SHOWN, AWAY, Step::SelectSource(23..=27)])];

pub(crate) const RANGE_SCREENS: &[Screen] = &[
    tab("range-link", linked, &[SELECT, Step::FollowFile(PATH), SHOWN, AWAY]),
    tab(
        "file-comment-drag",
        linked,
        &[SELECT, Step::FollowFile(PATH), SHOWN, AWAY, Step::CommentLines { from: START, to: END, dragging: true }],
    ),
    tab("file-comment-draft", linked, &[SELECT, Step::FollowFile(PATH), SHOWN, AWAY, MARK, READY, TYPE, AWAY]),
    tab(
        "file-comment-saved",
        saved,
        &[SELECT, OPEN, SOURCE, SHOWN, Step::WaitFor("comment-actions-timetable"), Step::Press("escape"), AWAY],
    ),
    tab("range-hover", example, &[SELECT, OPEN, AWAY, Step::CommentLines { from: START, to: START, dragging: true }]),
    tab("range-drag", example, &[SELECT, OPEN, AWAY, Step::CommentLines { from: START, to: END, dragging: true }]),
    tab(
        "range-across",
        example,
        &[SELECT, OPEN, AWAY, Step::CommentLines { from: END, to: OLD_START, dragging: true }],
    ),
    tab(
        "range-replacement",
        example,
        &[
            SELECT,
            OPEN,
            AWAY,
            Step::CommentLines { from: END, to: OLD_START, dragging: false },
            READY,
            Step::Type("Can we keep first() for the morning display?"),
            AWAY,
        ],
    ),
    tab("range-draft", example, &[SELECT, OPEN, AWAY, MARK, READY, TYPE, AWAY]),
    tab("range-split", example, &[SELECT, WIDE, OPEN, SPLIT, AWAY, MARK, READY, TYPE, AWAY]),
    tab("range-saved", saved, &[SELECT, OPEN, AWAY]),
    tab(
        "range-removed",
        removed,
        &[
            SELECT,
            WIDE,
            OPEN,
            SPLIT,
            Step::WaitFor("comment-actions-timetable"),
            Step::Click("comment-actions-timetable"),
            Step::ClickItem("Edit"),
            READY,
            AWAY,
        ],
    ),
    Screen {
        name: "range-chat",
        hub: Some(saved),
        frame: COMPOSER,
        steps: &[SELECT, OPEN, Step::Click("add-to-chat-timetable"), AWAY],
    },
];

fn linked() -> TestHub {
    let reply = format!("[The next departure]({PATH}:23-27).");
    timetable(vec![text("msg-1", &reply)], None)
}

fn example() -> TestHub {
    timetable(vec![], None)
}

fn saved() -> TestHub {
    timetable(vec![], Some((DiffSide::New, 27, QUESTION)))
}

fn removed() -> TestHub {
    timetable(vec![], Some((DiffSide::Old, 25, "Does the station display still need the first train of the day?")))
}

fn timetable(events: Vec<EventBody>, comment: Option<(DiffSide, u32, &str)>) -> TestHub {
    let hub = TestHub::new();
    let focus = worlds::sidebar(&hub);
    hub.chat(&focus, SessionStatus::Idle, events);
    hub.set_worktree(WorktreeFiles { paths: vec![PATH.into()], folders: vec![], truncated: false });
    hub.set_base_file(PATH, FileContents::Text { text: format!("{BEFORE}{OLD}{AFTER}"), version: None });
    hub.update_all_files(|files| files.worktree_texts.write(PATH, &format!("{BEFORE}{NEW}{AFTER}")));
    let old = OLD.replace('\n', "\n-");
    let new = NEW.replace('\n', "\n+");
    let patch = format!(
        "diff --git a/{PATH} b/{PATH}\n--- a/{PATH}\n+++ b/{PATH}\n@@ -20,9 +20,11 @@\n     }}\n \n     /// The next train on the departure board.\n-{old}\n+{new}\n \n     pub fn for_platform(&self, platform: u8) -> Vec<&Departure> {{\n         self.departures\n"
    );
    hub.set_diff(&focus, GitDiff { base_commit: CommitId::from(patch::BASE_COMMIT), patch, truncated: false });
    if let Some((side, line, text)) = comment {
        hub.add_comment(&DiffComment {
            id: CommentId::from("timetable"),
            workspace_id: focus,
            path: PATH.into(),
            side,
            line,
            range: Some(CommentRange {
                old: (side == DiffSide::Old).then_some(LineSpan { first: 23, last: line }),
                new: (side == DiffSide::New).then_some(LineSpan { first: 23, last: line }),
                context: false,
            }),
            text: text.into(),
            created_at_ms: 0,
            rev: Rev::default(),
        });
    }
    hub
}

const OLD: &str = "    pub fn first(&self) -> Option<&Departure> {\n        self.departures.first()\n    }";
const NEW: &str = "    pub fn next(&self, now: Minute) -> Option<&Departure> {
        self.departures
            .iter()
            .find(|train| !train.cancelled && train.time >= now)
    }";

const BEFORE: &str = "//! A station’s departures in timetable order.

use crate::time::Minute;

pub struct Departure {
    pub destination: String,
    pub platform: u8,
    pub time: Minute,
    pub cancelled: bool,
}

pub struct Timetable {
    departures: Vec<Departure>,
}

impl Timetable {
    pub fn new(mut departures: Vec<Departure>) -> Self {
        departures.sort_by_key(|train| train.time);
        Self { departures }
    }

    /// The next train on the departure board.
";

const AFTER: &str = "

    pub fn for_platform(&self, platform: u8) -> Vec<&Departure> {
        self.departures
            .iter()
            .filter(|train| train.platform == platform)
            .collect()
    }
}

impl Departure {
    pub fn status(&self, now: Minute) -> &'static str {
        if self.cancelled {
            \"Cancelled\"
        } else if self.time < now {
            \"Departed\"
        } else {
            \"On time\"
        }
    }
}";
