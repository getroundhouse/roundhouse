//! How the desktop composer groups a running goal, the agent’s steps and queued prompts.

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{AnyElement, App, Div, IntoElement, ParentElement as _, Styled as _, Window, div};
use look::on_boards::Undecided;
use look::{ButtonKind, ControlSize, IconSize, IconSizing as _, Shaped as _, Space, Type, Typeset as _};
use protocol::capability::output::{Todo, TodoList, TodoStatus};
use protocol::capability::turns::GoalStatus;

use super::goal_questions::questions;
use super::goals::OBJECTIVE;
use crate::goals::Indicator;
use crate::satin;

#[derive(Clone, Copy)]
pub enum TrayContents {
    Nothing,
    Questions,
    Steps,
    Both,
    Queue,
    StepsAndQueue,
    Single,
    SingleWithSteps,
    All,
    NoGoal,
    OpenSteps,
    OverPrompt,
}

pub fn active_goal(beside: TrayContents) -> Undecided {
    use TrayContents::{All, Both, NoGoal, Nothing, OpenSteps, OverPrompt, Questions, Queue, Single, Steps};
    Undecided::new(move |window, cx| {
        let mut column = v_flex().w_full().px(Space::Large).pt(Space::Large);
        if matches!(beside, Questions | Both | All | OverPrompt) {
            column = column.child(div().pb(Space::Small).child(questions(window, cx).in_card()));
        }
        let mut sections = Vec::new();
        if !matches!(beside, NoGoal | Single) {
            sections.push(heading(window, cx).into_any_element());
        }
        if !matches!(beside, Nothing | Questions | Queue | Single) {
            sections.extend(steps(matches!(beside, OpenSteps), window, cx));
        }
        if !matches!(beside, Nothing | Questions | Steps | Both) {
            sections.push(queue(beside, window, cx).into_any_element());
        }
        column.children(crate::composer_tray(sections, window, cx)).into_any_element()
    })
}

fn heading(window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let active = Indicator::Status(GoalStatus::Active);
    let pause = look::button("pause-goal", ButtonKind::Borderless, ControlSize::Small, "Pause").icon(IconName::Pause);
    let icon = active.icon(IconSize::Regular, window, cx);
    let slot = h_flex().flex_none().size(look::Size::Inline.width(window)).justify_center().child(icon);
    let label =
        div().typeset(Type::Detail, window).emphasis().child(satin::label(active.title(), satin::Finish::Copper, cx));
    let row = h_flex().w_full().px(Space::Medium).py(Space::Small).gap(Space::Small).typeset(Type::Body, window);
    let objective = div().min_w_0().flex_1().truncate().emphasis().child(OBJECTIVE);
    row.bg(colors.inset)
        .child(slot)
        .child(label)
        .child(objective)
        .child(pause)
        .child(Icon::new(IconName::ChevronUp).sized(IconSize::Small, window).text_color(colors.text_faint))
}

fn queue(beside: TrayContents, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let first = if matches!(beside, TrayContents::OverPrompt) {
        "Update the guide with the new sidebar shortcuts."
    } else {
        "Update the guide."
    };
    let prompts = [first, "Commit the changes.", "Open a pull request."];
    let single = matches!(beside, TrayContents::Single | TrayContents::SingleWithSteps);
    let waiting = if single { &prompts[..1] } else { &prompts[..] };
    let lines = waiting.iter().enumerate().map(|(index, &prompt)| {
        let pointing = matches!(beside, TrayContents::OverPrompt) && index == 0;
        prompt_row(prompt, index, pointing, window, cx)
    });
    let icon = Icon::new(IconName::MessageSquare).sized(IconSize::Regular, window).text_color(colors.text_muted);
    let label = h_flex()
        .flex_none()
        .gap(Space::Small)
        .pl(Space::Small)
        .h(ControlSize::Small.height(window) + Space::Small.size())
        .child(h_flex().flex_none().w(look::Size::Inline.width(window)).justify_center().child(icon))
        .child(div().flex_none().typeset(Type::Detail, window).text_color(colors.text_muted).child("Queued"));
    h_flex()
        .w_full()
        .items_start()
        .p(Space::XSmall)
        .gap(Space::XSmall)
        .child(label)
        .child(v_flex().min_w_0().flex_1().children(lines))
}

fn prompt_row(prompt: &'static str, index: usize, pointing: bool, window: &Window, cx: &App) -> Div {
    let row = h_flex().w_full().gap(Space::Small).px(Space::Small).py(Space::XSmall).corners(look::Corner::Control);
    let text = div().min_w_0().flex_1().truncate().typeset(Type::Body, window).child(prompt);
    let mut buttons = h_flex().flex_none().gap(Space::XSmall);
    for (name, icon) in [("Edit", IconName::Pencil), ("Remove", IconName::Trash), ("Steer", IconName::ArrowUp)] {
        buttons =
            buttons.child(look::icon_button((name, index), ButtonKind::Quiet, ControlSize::Small, icon).tooltip(name));
    }
    if pointing {
        row.bg(look::colors(cx).inset).child(text).child(buttons)
    } else {
        row.child(text).child(buttons.invisible())
    }
}

fn steps(open: bool, window: &Window, cx: &App) -> Option<AnyElement> {
    let step = |text: &str, status| Todo {
        id: None,
        text: text.into(),
        status,
        doing: None,
        priority: None,
        after: Vec::new(),
    };
    let list = TodoList {
        items: vec![
            step("Read the workspace records", TodoStatus::Done),
            step("Draw the sidebar badge", TodoStatus::Done),
            step("Running workspace tests and galleries", TodoStatus::InProgress),
            step("Check the narrower sidebar", TodoStatus::Pending),
        ],
        note: None,
    };
    crate::steps_tray(&list, open, false, |_, _| {}, window, cx)
}
