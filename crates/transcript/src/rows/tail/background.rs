//! Past what there's room for, the tasks of a group are one line, which opens to them, as `crate::task_lines` says.

use client_core::calls::UNDESCRIBED;
use client_core::tasks::Says;
use client_core::tool_servers::ToolServerNames;
use client_core::waits;
use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Div, ElementId, InteractiveElement as _, IntoElement, ParentElement,
    StatefulInteractiveElement as _, Styled, TestSupportExt as _, WeakEntity, Window, div,
};
use look::{Moving, TaskRing, Tooltipped as _};
use protocol::event::AgentTask;
use protocol::model::{FollowId, FollowUntil, PullRequestFollow, ToldBy, WaitRead};

use super::{clipped, tail_line};
use crate::folds::{Fold, Folds};
use crate::rows::Shared;
use crate::rows::line::{SIZE, START_CHARS, lead, on_two_rows, opening};
use crate::rows::tools::agent::{Opens, open_tab, tab_title};
use crate::task_lines::{TaskGroup, TaskLine, task_lines};
use crate::transcript::{OpenFollow, Transcript};

pub(super) fn lines(
    tasks: &[AgentTask],
    folds: &Folds,
    names: &ToolServerNames,
    shared: &Shared,
    window: &Window,
    cx: &App,
) -> Vec<AnyElement> {
    let line = |line| match line {
        TaskLine::Task(group, task) => going(group, task, names, shared, window, cx).into_any_element(),
        TaskLine::Several { group, tasks, open } => several(group, &tasks, open, names, shared, window, cx),
        // Set in by a mark's width and the line's own gap, so its mark starts where the group's words do.
        TaskLine::Under(group, task) => tail_line(window, cx)
            .child(div().flex_none().w(look::Size::Inline.width(window)))
            .child(going(group, task, names, shared, window, cx).flex_1().min_w_0())
            .into_any_element(),
    };
    task_lines(tasks, folds).into_iter().map(line).collect()
}

/// The ring or the robot says it's in the background, so a line's words don't. The fan is the agent's, so no task has
/// one.
fn mark(group: TaskGroup, shared: &Shared, cx: &App) -> (AnyElement, &'static str) {
    match group {
        TaskGroup::Subagents => (shared.moving.room(Moving::Robot).into_any_element(), "Running in the background"),
        TaskGroup::Commands => {
            (shared.moving.room(Moving::TaskRing(TaskRing::Running)).into_any_element(), "Running in the background")
        }
        TaskGroup::Monitors => (ring(TaskRing::Watching, cx), "Watching in the background"),
    }
}

/// Its marks say as much as the tasks' lines would about whether anything is running and how many there are, and while
/// it's closed, what each is for, fainter.
fn several(
    group: TaskGroup,
    tasks: &[&AgentTask],
    open: bool,
    names: &ToolServerNames,
    shared: &Shared,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let colors = look::colors(cx);
    let (mark, pointed_at) = mark(group, shared, cx);
    let count = format!("{} {}", tasks.len(), group.name());
    let this = shared.this.clone();
    let set_open = move |cx: &mut App| {
        let _ = this.update(cx, |t, cx| t.set_open_at_end(group.key(), Fold::Tasks, !open, cx));
    };
    opening(group.key().element("several"), count.clone().into(), open, set_open, window, cx)
        .text_color(colors.text_muted)
        .says(pointed_at, window)
        .child(lead(mark, look::Size::Inline.width(window), open, window, cx))
        .child(div().flex_none().child(count))
        .when(!open, |line| line.child(clipped(what_for(tasks, names)).min_w_0().text_color(colors.text_faint)))
        .test_support()
        .into_any_element()
}

/// What the tasks are for, as far as a line could have room for.
fn what_for(tasks: &[&AgentTask], names: &ToolServerNames) -> String {
    let mut said = String::new();
    for what in tasks.iter().filter_map(|task| Says::of(task, names)).map(Says::into_words) {
        if said.len() >= START_CHARS {
            break;
        }
        if !said.is_empty() {
            said.push_str(" \u{b7} ");
        }
        said.push_str(&what);
    }
    said
}

/// A subagent has the robot its call's line has, so its line reads as that call, and the button that opens the subagent
/// tab once the agent has said which subagent it is.
fn going(
    group: TaskGroup,
    task: &AgentTask,
    names: &ToolServerNames,
    shared: &Shared,
    window: &Window,
    cx: &App,
) -> Div {
    let (mark, pointed_at) = mark(group, shared, cx);
    let open = Opens::task(task).map(|opens| {
        let id = ElementId::Name(format!("background-open/{}", task.id).into());
        open_tab(id, opens, &tab_title(task, names), &shared.this).into_any_element()
    });
    let says = Says::of(task, names).unwrap_or_else(|| Says::For(group.one().to_string()));
    in_the_background(("background", task.id.as_str()), mark, said(says), pointed_at, open, window, cx)
}

/// A follow told by its task, which an older worker's wait tool started, with the ring a monitor has, held still,
/// since nothing runs for it here. Pointing at it says what ends it.
pub(super) fn wait_line(
    open: &OpenFollow,
    followed: &PullRequestFollow,
    shared: &Shared,
    window: &Window,
    cx: &App,
) -> Div {
    let (text, pointed_at) = wait_words(followed, open.read.as_ref());
    let wait = &open.follow;
    let stop = stop_waiting(&wait.id, &shared.this);
    let mark = ring(TaskRing::Watching, cx);
    in_the_background(("wait", wait.id.as_str()), mark, said(Says::For(text)), pointed_at, Some(stop), window, cx)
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
pub(super) struct Said {
    pub(super) words: Div,
    pub(super) label: String,
    /// What goes on the row under the words, which only a compact layout has, so it isn't cut off for what the words
    /// name.
    pub(super) under: Option<Div>,
}

/// What a task's line says: the command as code where the agent didn't say what it's for.
fn said(says: Says) -> Said {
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
pub(super) fn in_the_background(
    (kind, key): (&str, &str),
    lead: AnyElement,
    Said { words, label, under }: Said,
    pointed_at: &'static str,
    button: Option<AnyElement>,
    window: &Window,
    cx: &App,
) -> Div {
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

pub(super) fn ring(ring: TaskRing, cx: &App) -> AnyElement {
    look::task_ring(ring, cx).into_any_element()
}
