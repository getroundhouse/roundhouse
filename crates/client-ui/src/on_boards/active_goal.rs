//! How the desktop composer groups a running goal, the agent’s steps and queued prompts.

use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{AnyElement, App, Div, IntoElement, ParentElement as _, ScrollHandle, Styled as _, Window, div};
use look::on_boards::Undecided;
use look::{ButtonKind, ControlSize, Space, Type, Typeset as _};
use protocol::capability::output::{Todo, TodoList, TodoStatus};

use super::goal_questions::questions;
use super::goals::{GoalView, goal_heading};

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
            sections.push(goal_heading(GoalView::Active).into_any_element());
        }
        if !matches!(beside, Nothing | Questions | Queue | Single) {
            sections.extend(steps(matches!(beside, OpenSteps), window, cx));
        }
        if !matches!(beside, Nothing | Questions | Steps | Both) {
            sections.push(queue(beside, window, cx));
        }
        column.children(crate::composer_tray(sections, window, cx)).into_any_element()
    })
}

fn queue(beside: TrayContents, window: &Window, cx: &App) -> AnyElement {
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
        prompt_row(prompt, index, pointing, window, cx).into_any_element()
    });
    crate::queued_prompts(lines, false, &ScrollHandle::new(), window, cx)
}

fn prompt_row(prompt: &'static str, index: usize, pointing: bool, window: &Window, cx: &App) -> Div {
    let row = crate::queued_prompt_row();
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
