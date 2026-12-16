use client_core::calls::{Action, Other};
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, Div, IntoElement, ParentElement, SharedString, Window};
use serde_json::Value;

use super::line::{CallLine, call_line};
use super::output::Output;
use super::{Answer, Outcome, Toggle, block, line};
use crate::find::Part as Text;
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::rows::shown::Gather;

pub(super) fn draw(
    other: &Other,
    server: Option<&SharedString>,
    input: &Value,
    answer: Option<&Answer>,
    toggle: &Toggle,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let icon = if server.is_some() { IconName::Plug } else { IconName::Wrench };
    let detail = other.detail.clone().filter(|_| !toggle.open);
    let line = call_line(toggle.line_id(), icon, other.title.clone())
        .when_some(server.cloned(), |line, server| {
            line.chip(look::chip(look::ChipKind::Server, look::ChipSize::Regular, server))
        })
        .when_some(other.tool.clone(), CallLine::note)
        .when_some(detail, CallLine::code)
        .shows_output(true);
    // With no description, the title is the tool's name, made readable by the app.
    let line = if other.tool.is_some() { line.found(toggle) } else { line };
    let opened = || Some(opened(input, answer, toggle, window, cx).into_any_element());
    line::drawn(line, answer, opened, toggle, window, cx)
}

/// Keep the call's input and output under the line, including the whole prompt.
pub(super) fn directed(
    target: &crate::transcript::Directed,
    input: &Value,
    answer: Option<&Answer>,
    toggle: &Toggle,
    window: &Window,
    cx: &App,
) -> AnyElement {
    use crate::transcript::DirectedKind;
    let (title, icon, chip_id, button_id) = match target.kind {
        DirectedKind::StartedChat(_) => ("Started", IconName::MessagesSquare, "started-chat", "open-chat"),
        DirectedKind::StartedWorkspace => ("Started", IconName::AppWindow, "started-workspace", "open-workspace"),
        DirectedKind::Action(action) => {
            let (icon, chip, open) = match action {
                Action::Stop => (IconName::MessagesSquare, "stopped-chat", "open-stopped-chat"),
                Action::Close => (IconName::MessagesSquare, "closed-chat", "open-closed-chat"),
                Action::Reopen => (IconName::MessagesSquare, "reopened-chat", "open-reopened-chat"),
                Action::RenameChat => (IconName::MessagesSquare, "renamed-chat", "open-renamed-chat"),
                Action::ChangeChat => (IconName::MessagesSquare, "changed-chat", "open-changed-chat"),
                Action::RenameWorkspace => (IconName::AppWindow, "renamed-workspace", "open-renamed-workspace"),
                Action::Archive => (IconName::AppWindow, "archived-workspace", "open-archived-workspace"),
                Action::Restore => (IconName::AppWindow, "restored-workspace", "open-restored-workspace"),
                Action::AnswerQuestion => {
                    (IconName::MessageCircleQuestionMark, "answered-question", "open-answered-chat")
                }
                Action::Message => (IconName::MessagesSquare, "message-chat", "open-message"),
                Action::Follow => (IconName::Bell, "followed-chat", "open-followed-chat"),
                Action::Unfollow => (IconName::BellOff, "unfollowed-chat", "open-unfollowed-chat"),
            };
            (action.title(), icon, chip, open)
        }
    };
    let chip = toggle.shared.chip(&target.chip, toggle.key.element(chip_id));
    let opens = target.kind != DirectedKind::Action(Action::Archive);
    let preview = |field: &str| line::start_while_closed(input.get(field)?.as_str()?, toggle.open);
    let summary = match &target.kind {
        DirectedKind::StartedChat(agent) => preview("prompt").map(|prompt| format!("{agent} · {prompt}")),
        DirectedKind::StartedWorkspace => preview("prompt"),
        DirectedKind::Action(Action::Message) => preview("text"),
        DirectedKind::Action(Action::ChangeChat) if !toggle.open => Some(
            ["model", "effort", "mode"]
                .iter()
                .filter_map(|field| input.get(field)?.as_str())
                .collect::<Vec<_>>()
                .join(" · "),
        ),
        DirectedKind::Action(_) => None,
    };
    let line = call_line(toggle.line_id(), icon, title)
        .chip(chip)
        .when_some(summary, CallLine::summary)
        .accessibility_label(format!("{title} {}", target.chip.name()))
        .when(opens, |line| line.action(toggle.shared.open_button(&target.chip, toggle.key.element(button_id))))
        .shows_output(true);
    let opened = || Some(opened(input, answer, toggle, window, cx).into_any_element());
    line::drawn(line, answer, opened, toggle, window, cx)
}

pub(super) fn shown(other: &Other, input: &Value, answer: Option<&Answer>, key: &ItemKey, gather: &mut Gather) {
    if other.tool.is_some() {
        gather.plain(key, Text::Title, &other.title);
    }
    shown_opened(input, answer, key, gather);
}

/// What [`opened`] shows.
pub(super) fn shown_opened(input: &Value, answer: Option<&Answer>, key: &ItemKey, gather: &mut Gather) {
    gather.inside(key, Fold::Output, |gather| {
        gather.plain(key, Text::Input, &json(input));
        if let Some(answer) = came_back(answer) {
            Output::of(answer).shown(key, gather);
        }
    });
}

/// What the call sent back, unless the person denied it, in which case nothing came back and the call's line says so.
fn came_back(answer: Option<&Answer>) -> Option<&Answer> {
    answer.filter(|answer| !matches!(answer.outcome(), Outcome::Denied(_)))
}

fn json(input: &Value) -> String {
    serde_json::to_string_pretty(input).unwrap_or_default()
}

/// The call's input, then what came back.
pub(super) fn opened(input: &Value, answer: Option<&Answer>, toggle: &Toggle, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    block::frame(cx)
        .child(block::label("Input", window, cx))
        .child(block::input(toggle, "json", json(input), window, cx))
        .when_some(came_back(answer), |d, answer| {
            let color = if answer.failure().is_some() { colors.error } else { colors.text };
            let images = answer.images();
            let output = Output::of(answer);
            let frame = d.child(block::separator()).child(output.heading(toggle, window, cx));
            output
                .draw(frame, toggle, color, window, cx)
                .when(!images.is_empty(), |d| d.child(block::images(images, window, cx)))
        })
}
