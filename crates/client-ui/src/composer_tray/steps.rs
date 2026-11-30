//! The agent's current steps, shown in the composer tray: a one-line collapsed summary by default, opening in place
//! to show every step and an optional note with scrolling past [`super::TRAY_ROWS_MOST_HEIGHT`].

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, TestSupportExt as _, Window, div, px,
};
use look::{Hand as _, IconSizing as _, InRegion as _, Lined as _, Reach, Region, TaskRing, Typeset as _};
use protocol::capability::output::{Todo, TodoList, TodoStatus};
use protocol::short_text::one_line;

use super::TRAY_ROWS_MOST_HEIGHT;

/// Per-chat toggle state for the steps tray: collapsed by default, auto-collapsing once when every step finishes
/// without fighting a person who expands a finished list afterwards, and resetting once the list clears.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StepsTrayState {
    open: bool,
    were_finished: bool,
}

impl StepsTrayState {
    pub fn is_open(self) -> bool {
        self.open
    }

    /// Syncs against `todos` first so toggling an already-finished list records it as seen, then flips open/closed.
    pub fn toggle(&mut self, todos: Option<&TodoList>) {
        self.sync(todos);
        self.open = !self.open;
    }

    /// Updates state from the chat's current `todos` (`None` or empty clears). Returns whether open/finished changed.
    pub fn sync(&mut self, todos: Option<&TodoList>) -> bool {
        let before = *self;
        match todos.filter(|list| !list.items.is_empty()) {
            None => *self = Self::default(),
            Some(list) => {
                let finished = list.is_finished();
                if finished && !self.were_finished {
                    self.open = false;
                }
                self.were_finished = finished;
            }
        }
        *self != before
    }
}

/// Which kind of leading mark the collapsed tray header draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StepTone {
    Finished,
    InProgress,
    Pending,
}

/// What a chat's step list says on one line while collapsed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct StepsSummary {
    pub(super) tone: StepTone,
    pub(super) headline: String,
    pub(super) count: Option<String>,
}

/// Summarises `todos` for the collapsed tray header, or `None` when the list is empty.
pub(super) fn steps_summary(todos: &TodoList) -> Option<StepsSummary> {
    if todos.items.is_empty() {
        return None;
    }
    let done = todos.items.iter().filter(|todo| todo.status == TodoStatus::Done).count();
    let total = todos.items.iter().filter(|todo| todo.status != TodoStatus::Cancelled).count();
    let active = todos.items.iter().find(|todo| todo.status == TodoStatus::InProgress);
    let (tone, headline) = if todos.is_finished() {
        (StepTone::Finished, done_headline(done))
    } else if let Some(current) = active {
        (StepTone::InProgress, step_label(current))
    } else {
        let next = todos.items.iter().find(|todo| !todo.status.is_finished());
        (StepTone::Pending, next.map_or_else(|| done_headline(done), step_label))
    };
    let count = (total > 0).then(|| format!("{done} / {total}"));
    Some(StepsSummary { tone, headline, count })
}

/// The steps tray section, or `None` when `todos` has no items. When `working` is false, any `InProgress` step holds
/// its ring still so an idle window asks for no animation frames.
pub fn steps_tray(
    todos: &TodoList,
    open: bool,
    working: bool,
    on_toggle: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> Option<AnyElement> {
    let summary = steps_summary(todos)?;
    let handheld = Reach::now() == Reach::Handheld;
    let ring = if working { TaskRing::Running } else { TaskRing::Watching };
    let header = steps_header(&summary, open, handheld, ring, on_toggle, cx);
    let tray = v_flex().region(Region::Steps).w_full().child(header).when(open, |tray| {
        tray.children(steps_note(todos, handheld, cx)).child(steps_rows(&todos.items, handheld, ring, cx))
    });
    Some(tray.into_any_element())
}

fn steps_header(
    summary: &StepsSummary,
    open: bool,
    handheld: bool,
    ring: TaskRing,
    on_toggle: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let colors = look::colors(cx);
    let chevron = if open { IconName::ChevronDown } else { IconName::ChevronUp };
    let header = h_flex()
        .id("steps-toggle")
        .w_full()
        .items_center()
        .gap(look::Space::Small)
        .hand()
        .aria_expanded(open)
        .when(handheld, |row| row.h(look::RowSize::Regular.height()).px(look::Space::Large))
        .when(!handheld, |row| row.px(look::Space::Medium).py(look::Space::Small).hover(|s| s.bg(colors.inset)))
        .when(open, |row| row.line_under(cx))
        .on_click(move |_, window, cx| on_toggle(window, cx));
    let header = if open {
        header.child(div().flex_1().min_w_0().typeset(look::Type::Detail).text_color(colors.text_muted).child("Steps"))
    } else {
        let icon = collapsed_icon(summary.tone, ring, cx);
        let text = if summary.tone == StepTone::Finished {
            div().flex_1().min_w_0().truncate().typeset(look::Type::Detail).text_color(colors.text_muted)
        } else {
            div().flex_1().min_w_0().truncate().typeset(look::Type::Body).text_color(colors.text)
        };
        header.child(status_slot(icon)).child(text.child(summary.headline.clone()))
    };
    header
        .when_some(summary.count.clone(), |row, count| {
            row.child(div().flex_none().typeset_code(cx).text_color(colors.text_faint).child(count))
        })
        .child(Icon::new(chevron).sized(look::IconSize::Small).flex_none().text_color(colors.text_faint))
        .test_support()
        .into_any_element()
}

fn collapsed_icon(tone: StepTone, ring: TaskRing, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    match tone {
        StepTone::Finished => {
            Icon::new(IconName::CircleCheck).sized(look::IconSize::Regular).text_color(colors.done).into_any_element()
        }
        StepTone::InProgress => look::task_ring(ring, cx).into_any_element(),
        StepTone::Pending => {
            Icon::new(IconName::Circle).sized(look::IconSize::Regular).text_color(colors.text_faint).into_any_element()
        }
    }
}

fn steps_note(todos: &TodoList, handheld: bool, cx: &App) -> Option<AnyElement> {
    let note = todos.note.as_deref().map(str::trim).filter(|note| !note.is_empty())?;
    let note = div()
        .when(handheld, |d| d.px(look::Space::Large))
        .when(!handheld, |d| d.px(look::Space::Medium))
        .pt(look::Space::Small)
        .pb(look::Space::XSmall)
        .typeset(look::Type::Detail)
        .text_color(look::colors(cx).text_faint)
        .child(note.to_string());
    Some(note.into_any_element())
}

fn steps_rows(items: &[Todo], handheld: bool, ring: TaskRing, cx: &App) -> AnyElement {
    div()
        .id("steps-rows")
        .max_h(px(TRAY_ROWS_MOST_HEIGHT))
        .overflow_y_scroll()
        .when(handheld, |d| d.py(look::Space::XSmall))
        .when(!handheld, |d| d.p(look::Space::XSmall))
        .children(items.iter().enumerate().map(|(index, todo)| step_row(index, todo, handheld, ring, cx)))
        .test_support()
        .into_any_element()
}

fn step_row(index: usize, todo: &Todo, handheld: bool, ring: TaskRing, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let label = step_label(todo);
    let (icon, text, skipped) = match todo.status {
        TodoStatus::Done => (
            Icon::new(IconName::CircleCheck).sized(look::IconSize::Regular).text_color(colors.done).into_any_element(),
            div().flex_1().min_w_0().truncate().typeset(look::Type::Body).text_color(colors.text_faint).child(label),
            false,
        ),
        TodoStatus::InProgress => (
            look::task_ring(ring, cx).into_any_element(),
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .typeset(look::Type::Body)
                .emphasis()
                .text_color(colors.text)
                .child(label),
            false,
        ),
        TodoStatus::Pending | TodoStatus::Unknown => (
            Icon::new(IconName::Circle).sized(look::IconSize::Regular).text_color(colors.text_faint).into_any_element(),
            div().flex_1().min_w_0().truncate().typeset(look::Type::Body).text_color(colors.text_muted).child(label),
            false,
        ),
        TodoStatus::Cancelled => (
            Icon::new(IconName::CircleMinus)
                .sized(look::IconSize::Regular)
                .text_color(colors.text_faint)
                .into_any_element(),
            div().flex_1().min_w_0().truncate().typeset(look::Type::Body).text_color(colors.text_faint).child(label),
            true,
        ),
    };
    h_flex()
        .id(ElementId::Name(SharedString::from(format!("step-row-{index}"))))
        .w_full()
        .min_h(look::RowSize::Small.height())
        .items_center()
        .gap(look::Space::Small)
        .when(handheld, |row| row.px(look::Space::Large))
        .when(!handheld, |row| row.px(look::Space::Small))
        .child(status_slot(icon))
        .child(text)
        .when(skipped, |row| {
            row.child(div().flex_none().typeset(look::Type::Detail).text_color(colors.text_faint).child("skipped"))
        })
        .test_support()
        .into_any_element()
}

/// Keeps every row's status mark at the same width as an inline task ring, so the text beside them lines up.
fn status_slot(icon: AnyElement) -> impl IntoElement {
    h_flex().flex_none().size(look::Size::Inline.width()).items_center().justify_center().child(icon)
}

fn step_label(todo: &Todo) -> String {
    let chosen = if todo.status == TodoStatus::InProgress {
        todo.doing.as_deref().map(str::trim).filter(|doing| !doing.is_empty()).unwrap_or(todo.text.as_str())
    } else {
        todo.text.as_str()
    };
    one_line(chosen, usize::MAX)
}

fn done_headline(done: usize) -> String {
    match done {
        0 => "All steps skipped".into(),
        1 => "1 step done".into(),
        count => format!("All {count} steps done"),
    }
}
