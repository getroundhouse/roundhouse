//! Past what there's room for, the tasks of a group are one line, which opens to them, as `crate::task_lines` says.

use ::transcript::calls::UNDESCRIBED;
use client_core::tasks::Says;
use client_core::tool_servers::ToolServerNames;
use client_core::waits;
use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Div, ElementId, InteractiveElement as _, IntoElement, ParentElement, RenderOnce, SharedString,
    StatefulInteractiveElement as _, Styled, TestSupportExt as _, WeakEntity, Window, div,
};
use look::{TaskRing, Tooltipped as _};
use protocol::event::AgentTask;
use protocol::model::{FollowId, FollowUntil, PullRequestFollow, ToldBy, WaitRead};

use super::{BackgroundRow, Preview, clipped, following, grouped_rows, mark, tail_line};
use crate::folds::{Fold, Folds};
use crate::rows::Shared;
use crate::rows::line::{SIZE, on_two_rows};
use crate::rows::tools::agent::{Opens, open_tab, tab_title};
use crate::task_lines::{Group, TaskGroup, Work};
use crate::transcript::{FollowStatus, Transcript};

#[derive(Clone, Copy)]
struct Live<'a> {
    work: &'a Work,
    names: &'a ToolServerNames,
    shared: &'a Shared,
}

impl BackgroundRow for Live<'_> {
    fn group(self) -> Group {
        self.work.group()
    }

    fn line(self, window: &Window, cx: &App) -> BackgroundLine {
        match self.work {
            Work::Task(group, task) => going(*group, task, self.names, self.shared, cx),
            Work::Follow(open) => following::line(open, self.shared, window, cx),
        }
    }

    fn preview(self) -> Preview {
        match self.work {
            Work::Task(_, task) => Preview::Words(Says::of(task, self.names).map(Says::into_words)),
            Work::Follow(open) => Preview::Follow(following::preview(open, self.shared)),
        }
    }
}

pub(super) fn lines(
    tasks: &[Work],
    folds: &Folds,
    names: &ToolServerNames,
    shared: &Shared,
    window: &Window,
    cx: &App,
) -> Vec<AnyElement> {
    grouped_rows(
        tasks.iter().map(|work| Live { work, names, shared }),
        |group| folds.is_open(&group.key(), Fold::Tasks),
        &shared.this,
        Some(&shared.moving),
        window,
        cx,
    )
}

/// A subagent has the robot its call's line has, so its line reads as that call, and the button that opens the subagent
/// tab once the agent has said which subagent it is.
fn going(group: TaskGroup, task: &AgentTask, names: &ToolServerNames, shared: &Shared, cx: &App) -> BackgroundLine {
    let (mark, pointed_at) = mark(Group::Tasks(group), Some(&shared.moving), cx);
    let open = Opens::task(task).map(|opens| {
        let id = ElementId::Name(format!("background-open/{}", task.id).into());
        open_tab(id, opens, &tab_title(task, names), &shared.this).into_any_element()
    });
    let says = Says::of(task, names).unwrap_or_else(|| Says::For(group.one().to_string()));
    BackgroundLine {
        key: ("background", task.id.to_string().into()),
        lead: mark,
        said: said(says),
        pointed_at,
        button: open,
    }
}

/// A follow told by its task, which an older worker's wait tool started, with the ring a monitor has, held still,
/// since nothing runs for it here. Pointing at it says what ends it.
pub(super) fn wait_line(
    open: &FollowStatus,
    followed: &PullRequestFollow,
    shared: &Shared,
    cx: &App,
) -> BackgroundLine {
    let (text, pointed_at) = wait_words(followed, open.read.as_ref());
    let wait = &open.follow;
    let stop = stop_waiting(&wait.id, &shared.this);
    let mark = ring(TaskRing::Watching, cx);
    BackgroundLine {
        key: ("wait", wait.id.to_string().into()),
        lead: mark,
        said: said(Says::For(text)),
        pointed_at,
        button: Some(stop),
    }
}

/// A wait with no reading says only what it waits on: any wait until the hub has read it, and one the singular tool
/// started, which nothing reads, and which is open only where an earlier hub's calling it off failed.
fn wait_words(wait: &PullRequestFollow, read: Option<&WaitRead>) -> (String, &'static str) {
    let pointed_at = match (read, wait.until) {
        (Some(_), _) => {
            "Until every watched pull request reaches the condition, or one needs the agent; Stop ends only this wait"
        }
        (None, FollowUntil::Checks | FollowUntil::RequiredChecks | FollowUntil::AllChecks) => {
            "Until its checks have run and none failed, or it needs the agent"
        }
        (None, FollowUntil::Done | FollowUntil::Merged | FollowUntil::Unknown) => {
            "Until it's merged or closed, or needs the agent"
        }
    };
    (waits::waiting(wait, read), pointed_at)
}

/// Its line goes as the hub records that. The agent's CLI hears as it next asks after its task, or with no agent
/// running, with the next prompt.
fn stop_waiting(wait: &FollowId, this: &WeakEntity<Transcript>) -> AnyElement {
    let (this, wait) = (this.clone(), wait.clone());
    look::button(
        ElementId::Name(format!("wait-stop/{wait}").into()),
        look::ButtonKind::Outlined,
        look::ControlSize::Small,
        "Stop",
    )
    .tooltip("Stop waiting, and tell the agent")
    .on_click(move |_, _, cx| {
        cx.stop_propagation();
        let _ = this.update(cx, |t, cx| t.stop_following(wait.clone(), ToldBy::Task, cx));
    })
    .into_any_element()
}

/// What a line in the background says, and what an assistive app reads it as.
pub(crate) struct Said {
    pub(super) words: Div,
    pub(super) label: String,
    /// What goes on the row under the words, which only a compact layout has, so it isn't cut off for what the words
    /// name.
    pub(super) under: Option<Div>,
}

/// What a task's line says: the command as code where the agent didn't say what it's for.
pub(crate) fn said(says: Says) -> Said {
    let words = match &says {
        Says::For(what) => clipped(what.clone()),
        Says::Runs(command) => div()
            .flex()
            .items_center()
            .min_w_0()
            .gap(look::Space::Small)
            .child(div().flex_none().child(UNDESCRIBED))
            .child(look::pill(look::PillKind::Plain, command.clone())),
    };
    Said { words, label: says.into_words(), under: None }
}

/// The button says what it does when pointed at, so the rest of the line says where it runs, and gives way to the
/// button, which stays at the far end. With a row under the words, the lead and the button stay on the first.
#[derive(IntoElement)]
pub(crate) struct BackgroundLine {
    pub(crate) key: (&'static str, SharedString),
    pub(crate) lead: AnyElement,
    pub(crate) said: Said,
    pub(crate) pointed_at: &'static str,
    pub(crate) button: Option<AnyElement>,
}

impl RenderOnce for BackgroundLine {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { key: (kind, key), lead, said: Said { words, label, under }, pointed_at, button } = self;
        let words = words.id(ElementId::Name(format!("{kind}-text/{key}").into())).aria_label(label).test_support();
        let described = div().id(ElementId::Name(format!("{kind}-{key}").into())).flex().flex_1().min_w_0();
        let first_row = || h_flex().flex_none().h(SIZE.height(window));
        let (line, button_at) = match under {
            None => {
                let described = described.items_center().gap(look::Space::Small).child(lead).child(words);
                (tail_line(window, cx).child(described.says(pointed_at, window).test_support()), div().flex_none())
            }
            Some(under) => {
                let first = h_flex().h(SIZE.height(window)).min_w_0().child(words);
                let under = Some(under.into_any_element());
                let described = on_two_rows(described.gap(look::Space::Small), lead, first, under, None, window);
                let line = tail_line(window, cx).h_auto().items_start();
                (line.child(described.says(pointed_at, window).test_support()), first_row())
            }
        };
        line.when_some(button, |line, button| line.child(button_at.child(button)))
    }
}

pub(super) fn ring(ring: TaskRing, cx: &App) -> AnyElement {
    look::task_ring(ring, cx).into_any_element()
}
