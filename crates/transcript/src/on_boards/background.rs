use client_core::tasks::Says;
use gpui_kit::component::v_flex;
use gpui_kit::{App, IntoElement, ParentElement as _, Styled as _, WeakEntity, Window};
use look::on_boards::Undecided;
use look::{ChipKind, ChipSize, PullRequestState, Space, Type, Typeset as _};

use crate::rows::{BackgroundLine, BackgroundRow, FollowChip, Preview, grouped_rows, mark, said};
use crate::task_lines::{Group, TaskGroup};
use crate::{follow_line, open_button};

#[derive(Clone, Copy)]
pub enum Background {
    Four,
    Five,
    Mixed,
    TwoOpen,
    Nine,
    NineOpen,
    LongCheck,
}

#[derive(Clone, Copy)]
enum Activity {
    Task(TaskGroup, &'static str),
    Follow(&'static str, Checks),
}

#[derive(Clone, Copy)]
enum Checks {
    Running,
    Queued,
    Failed(&'static str),
}

impl Checks {
    fn chip(self, number: &'static str) -> look::Chip {
        let state = match self {
            Self::Queued => PullRequestState::Queued,
            Self::Running | Self::Failed(_) => PullRequestState::Open,
        };
        look::chip(ChipKind::PullRequest, ChipSize::Regular, number).state(state)
    }

    fn progress(self) -> String {
        match self {
            Self::Running => "1 required check running".into(),
            Self::Queued => "Running checks in the queue".into(),
            Self::Failed(name) => format!("{name} failed"),
        }
    }
}

impl BackgroundRow for Activity {
    fn group(self) -> Group {
        match self {
            Self::Task(group, _) => Group::Tasks(group),
            Self::Follow(..) => Group::Follows,
        }
    }

    fn line(self, window: &Window, cx: &App) -> BackgroundLine {
        match self {
            Self::Task(group, label) => {
                let (mark, tooltip) = mark(Group::Tasks(group), None, cx);
                let button = (group == TaskGroup::Subagents).then(|| open_button(label).into_any_element());
                BackgroundLine {
                    key: ("background", label.into()),
                    lead: mark,
                    said: said(Says::For(label.into())),
                    pointed_at: tooltip,
                    button,
                }
            }
            Self::Follow(number, checks) => {
                follow_line(number, checks.progress()).chip(checks.chip(number)).into_line(window, cx)
            }
        }
    }

    fn preview(self) -> Preview {
        match self {
            Self::Task(_, label) => Preview::Words(Some(label.into())),
            Self::Follow(number, checks) => Preview::Follow(Some(FollowChip {
                chip: Box::new(move || checks.chip(number).into_any_element()),
                failure: matches!(checks, Checks::Failed(_)).then(|| checks.progress()),
            })),
        }
    }
}

pub fn background(case: Background) -> Undecided {
    Undecided::new(move |window, cx| {
        let open = matches!(case, Background::NineOpen | Background::TwoOpen);
        let rows = grouped_rows(sample(case).into_iter(), |_| open, &WeakEntity::new_invalid(), None, window, cx);
        v_flex()
            .typeset(Type::Body, window)
            .gap(Space::Small)
            .child(super::working("10.0s", None))
            .children(rows)
            .into_any_element()
    })
}

fn sample(case: Background) -> Vec<Activity> {
    use Activity::{Follow, Task};
    use Checks::{Failed, Queued, Running};
    use TaskGroup::{Commands, Monitors, Subagents};

    let four = [
        Task(Subagents, "Review the parser"),
        Task(Subagents, "Check the migration"),
        Follow("#1241", Running),
        Follow("#1242", Queued),
    ];
    match case {
        Background::Four => four.to_vec(),
        Background::Five => four.into_iter().chain([Follow("#1243", Running)]).collect(),
        Background::LongCheck => vec![
            Follow("#1241", Running),
            Follow("#1242", Queued),
            Follow("#1243", Running),
            Follow("#1244", Failed("Integration tests on Windows")),
            Follow("#1245", Queued),
        ],
        Background::Mixed => vec![
            four[0],
            four[1],
            Task(Commands, "Run the test suite"),
            Task(Monitors, "Watch the build log"),
            four[2],
            four[3],
            Follow("#1243", Failed("lint")),
        ],
        Background::TwoOpen => vec![
            four[0],
            four[1],
            Task(Subagents, "Update the fixtures"),
            Task(Commands, "Run the test suite"),
            four[2],
            four[3],
            Follow("#1243", Failed("lint")),
        ],
        Background::Nine | Background::NineOpen => vec![
            Follow("#1241", Running),
            Follow("#1242", Queued),
            Follow("#1243", Running),
            Follow("#1244", Running),
            Follow("#1245", Queued),
            Follow("#1246", Failed("lint")),
            Follow("#1247", Running),
            Follow("#1248", Running),
            Follow("#1249", Queued),
        ],
    }
}
