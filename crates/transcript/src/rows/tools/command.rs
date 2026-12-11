//! The command is faded, since the call's title has said what it does and what it printed is what's read.

use client_core::calls::Command;
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, Role, SharedString,
    StatefulInteractiveElement as _, Styled, TestSupportExt as _, Window, div, px,
};
use look::{RightClickMenu as _, Typeset as _};

use super::highlight::spans;
use super::line::call_line;
use super::{Answer, Outcome, Toggle, block, line};
use crate::find::{self, Part as Text};
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::rows::shown::Gather;
use crate::selection::Pieces;

/// How strongly the command's text shows, so it reads as a caption to what it printed.
const STRENGTH: look::Strength = look::Strength::XXStrong;
const GROUP: &str = "command";

pub(in crate::rows) const ICON: IconName = IconName::Terminal;

pub(super) fn draw(
    command: &Command,
    answer: Option<&Answer>,
    toggle: &Toggle,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let summary = command.summary();
    let line = call_line(toggle.line_id(), ICON, command.title())
        .when(!toggle.open, |line| line.marked_pill(summary.to_string(), toggle.marks(Text::Summary, summary)))
        .shows_output(true)
        .copies(command.command.trim().to_string());
    let line = if command.described().is_some() { line.found(toggle) } else { line };
    let opened = || Some(opened(command, answer, toggle, window, cx).into_any_element());
    line::drawn(line, answer, opened, toggle, window, cx)
}

pub(super) fn shown(command: &Command, answer: Option<&Answer>, key: &ItemKey, gather: &mut Gather) {
    if let Some(title) = command.described() {
        gather.plain(key, Text::Title, title);
    }
    gather.inside(key, Fold::Output, |gather| {
        gather.plain(key, Text::Command, command.command.trim());
        if let Some(text) = output(answer).filter(|text| !text.trim().is_empty()) {
            gather.plain(key, Text::Output, &block::output_text(text));
        }
    });
}

/// One the person denied never ran, so it printed nothing, and its line says it was denied.
fn output(answer: Option<&Answer>) -> Option<&str> {
    match answer?.outcome() {
        Outcome::Ran(text) => Some(text),
        Outcome::Failed(failure) => Some(failure.output),
        Outcome::Denied(_) => None,
    }
}

fn opened(command: &Command, answer: Option<&Answer>, toggle: &Toggle, window: &Window, cx: &App) -> Div {
    // In the order they're shown, since a command nested in another call's row has its texts placed in the order
    // they're made.
    let command = command_part(command, toggle, window, cx);
    let printed = output(answer);
    let lines =
        printed.filter(|text| !text.trim().is_empty()).map(|text| block::lines(toggle, Text::Output, text, window, cx));
    let aside = Aside::after(printed, answer.is_some_and(Answer::in_the_background))
        .map(|aside| aside.draw(toggle, window, cx));
    block::frame(cx)
        .child(command)
        .children(lines.into_iter().chain(aside).flat_map(|part| [block::separator().into_any_element(), part]))
}

/// What an opened command says faintly after what it printed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Aside {
    NoOutput,
    WentOn,
}

impl Aside {
    /// `printed` is `None` for a command still running, which says nothing. One that's done and printed nothing says
    /// so, so it doesn't look as if it's still waiting. One that went on in the background says that instead, since
    /// what it prints from then on goes to its task.
    fn after(printed: Option<&str>, in_the_background: bool) -> Option<Self> {
        if in_the_background {
            return Some(Aside::WentOn);
        }
        printed.filter(|text| text.trim().is_empty()).map(|_| Aside::NoOutput)
    }

    fn name(self) -> &'static str {
        match self {
            Aside::NoOutput => "no-output",
            Aside::WentOn => "background",
        }
    }

    fn says(self) -> &'static str {
        match self {
            Aside::NoOutput => "No output",
            Aside::WentOn => "Went on in the background",
        }
    }

    /// It isn't selectable, so a copy never takes it for output.
    fn draw(self, toggle: &Toggle, window: &Window, cx: &App) -> AnyElement {
        div()
            .id(toggle.key.element(self.name()))
            .px(look::Space::Medium)
            .py(look::Space::Small)
            .typeset_code(window, cx)
            .text_color(look::colors(cx).text_faint)
            .child(self.says())
            .test_support()
            .into_any_element()
    }
}

/// Wrapping under itself rather than under the `$`.
fn command_part(command: &Command, toggle: &Toggle, window: &Window, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let full: SharedString = command.command.trim().to_string().into();
    let marks = toggle.marks(Text::Command, &full);
    let id = toggle.key.element("command");
    let (drawn, layout) =
        find::marked_with_layout(full.clone(), &marks, &spans("sh", &full), Some(block::scroll_id(&id)));
    // What's selected is painted under what's faded, so it's as strong as the output's.
    let text = div()
        .id(ElementId::from((id.clone(), "text")))
        .role(Role::Label)
        .aria_label(full.clone())
        .opacity(STRENGTH.share())
        .child(drawn)
        .test_support();
    let part = div()
        .id(id.clone())
        .flex()
        .px(look::Space::Medium)
        .py(look::Space::Small)
        .text_color(colors.text)
        .child(div().flex_none().text_color(colors.text_faint).child("$\u{a0}"))
        .child(div().flex_1().min_w_0().child(text))
        // Room for the button, which is pinned over it, so the text never runs under the button. As wide as the
        // copy button, a small button's square, and kept under touch too, where there's no button, so the command
        // wraps in the same place whatever the input.
        .child(div().flex_none().ml(look::Space::Small).w(look::ControlSize::Small.height(window)))
        .test_support()
        .into_any_element();
    // All of it, the `$` and the space around the command too, so a press there is on the command.
    let selectable = block::selectable(toggle, Text::Command, &id, part, full.clone(), Pieces::whole(layout));
    // Half as tall as what it printed can be, so a long command leaves room for that.
    let scrolling = block::scrolling(&toggle.shared.selection, &id, selectable).max_height(px(block::MAX_HEIGHT / 2.0));
    let area = div()
        .id(ElementId::from((id.clone(), "area")))
        .relative()
        .group(GROUP)
        .typeset_code(window, cx)
        .child(scrolling)
        .children(copy_button(&id, full.clone(), window, cx))
        .test_support();
    area.copied_by_a_long_press(full, window)
}

/// Pinned over what scrolls, so it stays beside the first line's place however far a long command is scrolled.
fn copy_button(id: &ElementId, full: SharedString, window: &Window, cx: &App) -> Option<impl IntoElement> {
    let copy = look::copy_button_shown_while_over(GROUP, (id.clone(), "copy"), full, "Copy command", window, cx)?;
    let pinned = div()
        .absolute()
        .top_0()
        .right_0()
        .pt(look::Space::Small)
        .pr(look::Space::Medium)
        .flex()
        .items_center()
        // A line's height, so the button is centred on the command's first line.
        .child(div().w_0().child("\u{a0}"))
        .child(div().h_0().flex().items_center().child(copy));
    Some(pinned)
}

#[cfg(test)]
mod tests {
    use super::Aside;

    #[test]
    fn an_opened_command_says_when_it_printed_nothing_or_went_on_in_the_background() {
        let says = |printed, in_the_background| Aside::after(printed, in_the_background).map(Aside::says);

        assert_eq!(says(Some("ok\n"), false), None, "what it printed is enough");
        assert_eq!(says(Some(" \n"), false), Some("No output"));
        assert_eq!(says(None, false), None, "one still running shows only itself");
        assert_eq!(says(Some("Listening on 8080\n"), true), Some("Went on in the background"));
        assert_eq!(says(Some(""), true), Some("Went on in the background"), "in place of `No output`");
    }
}
