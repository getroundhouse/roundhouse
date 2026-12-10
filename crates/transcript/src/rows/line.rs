//! Each kind of call fills in the parts, and the line is the same for all of them.

use std::rc::Rc;

use client_core::calls::{Failure, first_line};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AnyView, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, Pixels, Role,
    SharedString, Stateful, StatefulInteractiveElement, Styled, TestSupportExt as _, Window, div, relative,
};
use look::{Hand as _, IconSizing as _, LineText, RightClickMenu as _, Shaped as _, Tooltipped as _};
use protocol::event::Denied;

use super::shown::Gather;
use super::tools::{Toggle, block};
use crate::calls::lines::Counts;
use crate::find::{self, Marks, Part as Text};
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::rows::around::{Answer, Outcome};

pub(super) const ICON: look::IconSize = look::IconSize::Large;
/// A small row, so calls in a row read as a list.
pub(super) const SIZE: look::RowSize = look::RowSize::Small;
const GROUP: &str = "tool-line";
/// More than a line has room for, so a long first line isn't copied to be cut off.
pub(super) const START_CHARS: usize = 160;

pub(super) struct Line {
    icon: IconName,
    title: SharedString,
    title_marks: Marks,
    parts: Vec<Part>,
    preview: Option<Preview>,
    /// Whether the line shows its call's output itself, so a failure's whole text isn't added under it.
    shows_output: bool,
    /// A failure with output still opens under `drawn`.
    opens: bool,
    /// It always shows, so the way it offers is seen before the pointer finds it.
    action: Option<AnyElement>,
    /// Under touch, when it isn't the title.
    copies: Option<SharedString>,
}

/// A line's preview, shown on a device that has hover. It stays while the pointer is on it, so what it holds can be
/// scrolled.
pub(super) type Preview = Rc<dyn Fn(&mut Window, &mut App) -> AnyView>;

pub(super) enum Part {
    Pill(SharedString, Marks),
    Chip(look::Chip),
    Badge(look::Badge),
    Code(SharedString),
    Note(SharedString),
    /// Faint, cut off with an ellipsis where the line ends.
    Summary(SharedString),
    Counts(Counts),
}

impl Line {
    pub(super) fn new(icon: IconName, title: impl Into<SharedString>) -> Self {
        Self {
            icon,
            title: title.into(),
            title_marks: Marks::default(),
            parts: Vec::new(),
            preview: None,
            shows_output: false,
            opens: true,
            action: None,
            copies: None,
        }
    }

    pub(super) fn found(mut self, toggle: &Toggle) -> Self {
        self.title_marks = toggle.marks(Text::Title, &self.title);
        self
    }

    pub(super) fn shows_output(mut self, shows: bool) -> Self {
        self.shows_output = shows;
        self
    }

    /// When false and there's no failure output to expand, `drawn` renders the line still, so it shows no hover chevron
    /// or empty frame.
    pub(super) fn opens(mut self, opens: bool) -> Self {
        self.opens = opens;
        self
    }

    pub(super) fn preview(mut self, preview: Preview) -> Self {
        self.preview = Some(preview);
        self
    }

    pub(super) fn action(mut self, action: AnyElement) -> Self {
        self.action = Some(action);
        self
    }

    /// Has a long press copy `text` under touch, rather than the line's title, which every other line copies.
    pub(super) fn copies(mut self, text: impl Into<SharedString>) -> Self {
        self.copies = Some(text.into());
        self
    }

    pub(super) fn part(mut self, part: impl Into<Option<Part>>) -> Self {
        self.parts.extend(part.into());
        self
    }

    pub(super) fn render(mut self, toggle: &Toggle, window: &Window, cx: &App) -> AnyElement {
        let (this, key, seq, fold, open) =
            (toggle.shared.this.clone(), toggle.key.clone(), toggle.seq, toggle.fold, toggle.open);
        let set_open = move |cx: &mut App| {
            let _ = this.update(cx, |t, cx| t.set_open(seq, key.clone(), fold, !open, cx));
        };
        // Under touch there's no preview, and a tap opens the line to what it would show.
        let preview = self.preview.take().filter(|_| !open);
        let frame = opening(toggle.key.element("call"), self.title.clone(), open, set_open, window, cx)
            .when_some(preview, |d, preview| d.previews(move |window, cx| preview(window, cx), window));
        let title = find::marked(self.title.clone(), &self.title_marks, &[], None);
        let lead = lead(glyph(self.icon, window, cx), look::Size::Inline.width(window), open, window, cx);
        let copies = self.copies.take().unwrap_or_else(|| self.title.clone());
        self.fill(frame, lead, title, &toggle.shared.line_text, cx)
            .test_support()
            .copied_by_a_long_press(copies, window)
    }

    /// The same as a call's, but with no way to open it, and nothing lit under the pointer.
    pub(super) fn still(
        mut self,
        id: ElementId,
        label: String,
        line_text: &LineText,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let frame = frame(window).id(id).role(Role::Label).aria_label(label);
        let title = find::marked(self.title.clone(), &self.title_marks, &[], None);
        let lead = still_icon(self.icon, window, cx);
        let copies = self.copies.take().unwrap_or_else(|| self.title.clone());
        self.fill(frame, lead, title, line_text, cx).test_support().copied_by_a_long_press(copies, window)
    }

    fn still_label(&self) -> String {
        let mut parts = vec![self.title.as_ref()];
        for part in &self.parts {
            if let Part::Note(note) = part {
                parts.push(note.as_ref());
            }
        }
        parts.join(", ")
    }

    /// The title and the parts give way to the button rather than pushing it off, since it always shows: the parts
    /// first, and then the title, which still takes at most most of what's left.
    fn fill(
        self,
        frame: Stateful<Div>,
        lead: impl IntoElement,
        title: impl IntoElement,
        line_text: &LineText,
        cx: &App,
    ) -> Stateful<Div> {
        let title = div().flex_none().max_w(relative(0.7)).overflow_hidden().text_ellipsis().child(title);
        let title = line_text.body.set(title);
        let parts = self.parts.into_iter().map(|part| part.render(line_text, cx));
        let frame = frame.child(lead);
        match self.action {
            None => frame.child(title).children(parts),
            Some(action) => frame
                .child(
                    h_flex().flex_1().min_w_0().overflow_hidden().gap(look::Space::Small).child(title).children(parts),
                )
                .child(div().flex_none().child(action)),
        }
    }
}

fn frame(window: &Window) -> Div {
    h_flex().h(SIZE.height(window)).gap(look::Space::Small).overflow_hidden().whitespace_nowrap()
}

impl Part {
    /// The start of what a line opens to, such as a thought, which shows only while the line's closed, since opened,
    /// all of it is under the line.
    pub(super) fn start_while_closed(text: &str, open: bool) -> Option<Self> {
        start_while_closed(text, open).map(|start| Part::Summary(start.into()))
    }

    /// Code, a note, a summary and counts go on the title's baseline. A pill and a chip are shapes, so they're centred.
    fn render(self, line_text: &LineText, cx: &App) -> AnyElement {
        let colors = look::colors(cx);
        match self {
            Part::Pill(text, marks) => {
                look::pill(look::PillKind::Plain, find::marked(text, &marks, &[], None)).into_any_element()
            }
            Part::Chip(chip) => chip.into_any_element(),
            Part::Badge(badge) => badge.into_any_element(),
            Part::Code(text) => line_text
                .code
                .set(div().min_w_0().overflow_hidden().text_ellipsis().text_color(colors.text_faint).child(text))
                .into_any_element(),
            Part::Note(text) => {
                line_text.body.set(div().flex_none().text_color(colors.text_faint).child(text)).into_any_element()
            }
            Part::Summary(text) => line_text
                .body
                .set(div().min_w_0().overflow_hidden().text_ellipsis().text_color(colors.text_faint).child(text))
                .into_any_element(),
            Part::Counts(Counts { added, removed }) => {
                look::lines_changed(look::LinesKind::Plain, added, removed).placed(&line_text.code).into_any_element()
            }
        }
    }
}

/// A tool call's line is one, and so is the line for several background tasks at the chat's end.
pub(super) fn opening(
    id: ElementId,
    label: SharedString,
    open: bool,
    on_click: impl Fn(&mut App) + 'static,
    window: &Window,
    cx: &App,
) -> Stateful<Div> {
    let hover = look::colors(cx).line_hover;
    frame(window)
        .id(id)
        .group(GROUP)
        .role(Role::Button)
        .aria_label(label)
        .aria_expanded(open)
        .mx(-look::Space::Small.size())
        .px(look::Space::Small)
        .corners(look::Corner::Control)
        .hand()
        .hover(move |d| d.bg(hover))
        .on_click(move |_, _, cx| on_click(cx))
}

/// It turns into the way to open or close the line while it's hovered.
pub(super) fn lead(mark: impl IntoElement, width: Pixels, open: bool, window: &Window, cx: &App) -> Div {
    let chevron = if open { IconName::ChevronDown } else { IconName::ChevronRight };
    let layer = || div().absolute().top_0().left_0();
    div().relative().flex_none().size(width).child(layer().group_hover(GROUP, Styled::invisible).child(mark)).child(
        layer()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .invisible()
            .group_hover(GROUP, Styled::visible)
            .child(Icon::new(chevron).sized(ICON, window).text_color(look::colors(cx).text)),
    )
}

/// Its place is as wide as a mark beside text, as the working line's and a task's are, so their words line up.
pub(super) fn still_icon(kind: IconName, window: &Window, cx: &App) -> Div {
    div().flex_none().size(look::Size::Inline.width(window)).child(glyph(kind, window, cx))
}

fn glyph(kind: IconName, window: &Window, cx: &App) -> Icon {
    Icon::new(kind).sized(ICON, window).text_color(look::colors(cx).text_faint)
}

/// `opened` is asked only while the call's open, after what went wrong is made, since a call nested in another's row
/// has its texts placed in the order they're made.
pub(super) fn drawn(
    line: Line,
    answer: Option<&Answer>,
    opened: impl FnOnce() -> Option<AnyElement>,
    toggle: &Toggle,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let failed = answer.and_then(Answer::failure);
    // The line under a failed call has room for the start of what went wrong, so opened, the call shows all of it.
    let whole_text = failed.map(|failed| failed.output).filter(|text| !line.shows_output && !text.trim().is_empty());
    let can_open = line.opens || whole_text.is_some();
    let whole = whole_text.filter(|_| toggle.open).map(|text| {
        let output = block::output(toggle, Text::Error, text, look::colors(cx).text_muted, window, cx);
        block::frame(cx).child(output)
    });
    let opened = if toggle.open && can_open { opened() } else { None };
    let head = if can_open {
        line.render(toggle, window, cx)
    } else {
        let label = line.still_label();
        line.still(toggle.key.element("call"), label, &toggle.shared.line_text, window, cx)
    };
    v_flex()
        .child(head)
        .when_some(failed, |d, failed| d.child(failure(&failed, window, cx)))
        .when_some(answer.and_then(denied), |d, denied| d.child(denial(denied, toggle, window, cx)))
        .children(whole)
        .children(opened)
        .into_any_element()
}

/// All of it, under the line, when what the call opens to doesn't show it already.
pub(super) fn shown_failure(answer: Option<&Answer>, shows_output: bool, key: &ItemKey, gather: &mut Gather) {
    let failed = answer.and_then(Answer::failure).map(|failed| failed.output).filter(|text| !text.trim().is_empty());
    if let Some(text) = failed.filter(|_| !shows_output) {
        gather.inside(key, Fold::Output, |gather| gather.plain(key, Text::Error, &block::output_text(text)));
    }
}

fn failure(failure: &Failure, window: &Window, cx: &App) -> AnyElement {
    failed_line(failure.label(), failure.message, window, cx).into_any_element()
}

/// Red, with `label` and the start of what went wrong, such as under a call that failed.
pub(crate) fn failed_line(label: impl Into<SharedString>, message: &str, window: &Window, cx: &App) -> Div {
    let error_colour = look::colors(cx).error;
    frame(window)
        .child(Icon::new(IconName::CircleX).flex_none().sized(ICON, window).text_color(error_colour))
        .child(div().flex_none().text_color(error_colour).child(label.into()))
        .when(!message.is_empty(), |d| d.child(look::pill(look::PillKind::Failure, message.to_string())))
}

fn denied(answer: &Answer) -> Option<&Denied> {
    if let Outcome::Denied(denied) = answer.outcome() { Some(denied) } else { None }
}

fn said(denied: &Denied) -> Option<&str> {
    denied.said.as_deref().map(str::trim).filter(|said| !said.is_empty()).map(first_line)
}

pub(super) fn shown_denial(answer: Option<&Answer>, key: &ItemKey, gather: &mut Gather) {
    if let Some(said) = answer.and_then(denied).and_then(said) {
        gather.plain(key, Text::Said, said);
    }
}

/// Quiet, since it's what they chose.
fn denial(denied: &Denied, toggle: &Toggle, window: &Window, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let muted = colors.text_muted;
    let said = said(denied);
    frame(window)
        .id("call-denied")
        .role(Role::Label)
        .aria_label(said.map_or_else(|| "Denied".to_string(), |said| format!("Denied: {said}")))
        .child(Icon::new(IconName::CircleX).flex_none().sized(ICON, window).text_color(colors.text_faint))
        .child(div().flex_none().text_color(muted).child("Denied"))
        .when_some(said, |d, said| {
            let words = find::marked(said.to_string().into(), &toggle.marks(Text::Said, said), &[], None);
            d.child(div().min_w_0().overflow_hidden().text_ellipsis().text_color(muted).child(words))
        })
        .test_support()
        .into_any_element()
}

/// The start of the first line of `text`, without the marks for code and emphasis, which the line can't draw.
fn start(text: &str) -> String {
    first_line(text).chars().filter(|c| !matches!(c, '`' | '*')).take(START_CHARS).collect()
}

fn start_while_closed(text: &str, open: bool) -> Option<String> {
    (!open).then(|| start(text))
}

#[cfg(test)]
mod tests {
    use super::{start, start_while_closed};

    #[test]
    fn a_line_shows_the_start_of_what_it_opens_to_only_while_it_s_closed() {
        let thought = "The junction comes before the sidings.\nThen each lever frame in its turn.";

        assert_eq!(start_while_closed(thought, false).as_deref(), Some("The junction comes before the sidings."));
        assert_eq!(start_while_closed(thought, true), None, "opened, it's under the line, so it isn't shown twice");
    }

    #[test]
    fn the_start_of_prose_leaves_out_markdown_s_marks() {
        assert_eq!(start("`slow` takes a **target** speed\nand more"), "slow takes a target speed");
    }

    #[test]
    fn prose_that_starts_with_a_blank_line_starts_where_its_words_do() {
        assert_eq!(start("\n  \nThe test says a train should slow."), "The test says a train should slow.");
    }
}
