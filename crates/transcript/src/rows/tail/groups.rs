//! One place draws the header, opens and closes the group and puts branches beside the ordinary rows.
use gpui_kit::component::h_flex;
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement, Styled as _, TestSupportExt as _, WeakEntity, Window, div,
};
use look::{Moving, MovingMarks, Size, Space, TaskRing, Tooltipped as _};

use super::background::{BackgroundLine, ring};
use super::clipped;
use super::expansion::branches;
use super::follow_chips::{FollowChip, fitted};
use crate::folds::Fold;
use crate::rows::line::{START_CHARS, lead, opening};
use crate::task_lines::{Group, Line, TaskGroup, work_lines};
use crate::transcript::Transcript;

pub(crate) trait BackgroundRow: Copy {
    fn group(self) -> Group;
    fn line(self, window: &Window, cx: &App) -> BackgroundLine;
    fn preview(self) -> Preview;
}

pub(crate) enum Preview {
    Words(Option<String>),
    Follow(Option<FollowChip>),
}

pub(crate) fn grouped_rows<T: BackgroundRow>(
    items: impl Iterator<Item = T>,
    is_open: impl Fn(Group) -> bool,
    this: &WeakEntity<Transcript>,
    moving: Option<&MovingMarks>,
    window: &Window,
    cx: &App,
) -> Vec<AnyElement> {
    let listed = items.map(|item| (item.group(), item)).collect();
    let mut rows = Vec::new();
    for line in work_lines(listed, is_open) {
        match line {
            Line::One(item) => rows.push(item.line(window, cx).into_any_element()),
            Line::Several { group, items, open } => {
                let key = group.key();
                let this = this.clone();
                let toggle = move |cx: &mut App| {
                    let _ = this.update(cx, |t, cx| t.set_open_at_end(group.key(), Fold::Tasks, !open, cx));
                };
                let count = format!("{} {}", items.len(), group.name());
                let (mark, pointed_at) = mark(group, moving, cx);
                let title = opening(key.element("several"), count.clone().into(), open, toggle.clone(), window, cx)
                    .text_color(look::colors(cx).text_muted)
                    .says(pointed_at, window)
                    .child(lead(mark, Size::Inline.width(window), open, window, cx))
                    .child(div().flex_none().child(count))
                    .test_support();
                if open {
                    rows.push(title.into_any_element());
                    let children = items.into_iter().map(|item| item.line(window, cx).into_any_element()).collect();
                    rows.push(branches(children, window).into_any_element());
                } else {
                    rows.push(with_preview(title, &items, toggle, cx));
                }
            }
        }
    }
    rows
}

fn with_preview<T: BackgroundRow>(
    title: impl IntoElement + ParentElement,
    items: &[T],
    toggle: impl Fn(&mut App) + Clone + 'static,
    cx: &App,
) -> AnyElement {
    let mut words = String::new();
    let mut chips = Vec::new();
    for item in items.iter().copied() {
        match item.preview() {
            Preview::Words(Some(what)) => {
                if !words.is_empty() {
                    words.push_str(" · ");
                }
                words.push_str(&what);
                if words.len() >= START_CHARS {
                    break;
                }
            }
            Preview::Follow(Some(chip)) => chips.push(chip),
            Preview::Words(None) | Preview::Follow(None) => {}
        }
    }
    // A chip opens the PR directly. Only the count and the overflow open the group.
    if !chips.is_empty() {
        h_flex().gap(Space::Small).child(title).child(fitted(chips, items.len(), toggle)).into_any_element()
    } else if words.is_empty() {
        title.into_any_element()
    } else {
        title.child(clipped(words).min_w_0().text_color(look::colors(cx).text_faint)).into_any_element()
    }
}

pub(crate) fn mark(group: Group, moving: Option<&MovingMarks>, cx: &App) -> (AnyElement, &'static str) {
    let running = "Running in the background";
    match group {
        Group::Tasks(TaskGroup::Subagents) => (
            moving.map_or_else(
                || look::robot_at_work(cx).into_any_element(),
                |marks| marks.room(Moving::Robot).into_any_element(),
            ),
            running,
        ),
        Group::Tasks(TaskGroup::Commands) => (
            moving.map_or_else(
                || ring(TaskRing::Running, cx),
                |marks| marks.room(Moving::TaskRing(TaskRing::Running)).into_any_element(),
            ),
            running,
        ),
        Group::Tasks(TaskGroup::Monitors) | Group::Follows => {
            (ring(TaskRing::Watching, cx), "Watching in the background")
        }
    }
}
