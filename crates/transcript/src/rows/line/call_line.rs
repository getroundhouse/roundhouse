//! A call's line, which each kind of call fills in.

use std::rc::Rc;

use client_core::calls::first_line;
use gpui_kit::assets::IconName;
use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AnyView, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, Role,
    SharedString, Stateful, StatefulInteractiveElement, Styled, TestSupportExt as _, Window, div, relative,
};
use look::{LineText, RightClickMenu as _, Tooltipped as _};

use super::frame::{frame, glyph, lead, opening, still_icon};
use crate::calls::lines::Counts;
use crate::find::{self, Marks, Part as Text};
use crate::rows::tools::Toggle;

/// How readily a summary shrinks, against 1 for the rest of a line, so it's cut off first, and a chip that gives way,
/// or code, only once it's gone.
const SUMMARY_GIVES_WAY: f32 = 1000.0;

/// The most of its row a title takes when something follows it there, so what follows has room.
const TITLE_BESIDE_PARTS: f32 = 0.7;

/// More than a line has room for, so a long first line isn't copied to be cut off.
pub(in crate::rows) const START_CHARS: usize = 160;

/// A call's line, as a turn shows it: its icon, its title and what follows them, which opens to what the call did. Each
/// kind of call fills in what follows, and the line is the same for all of them, and for a thought's and a failed
/// request's too. `id` is what tests find it by.
pub fn call_line(id: impl Into<ElementId>, icon: IconName, title: impl Into<SharedString>) -> CallLine {
    CallLine {
        id: id.into(),
        icon,
        title: title.into(),
        title_marks: Marks::default(),
        parts: Vec::new(),
        preview: None,
        shows_output: false,
        opens: true,
        open: false,
        on_toggle: None,
        action: None,
        copies: None,
        label: None,
        line_text: None,
    }
}

/// A line's Open, for what opens in a separate tab, such as a subagent's work. It's outlined, as a button that opens
/// something is, so it reads as the way in, apart from the line, whose click opens the call where it is.
pub fn open_button(id: impl Into<ElementId>) -> look::Button {
    look::button(id, look::ButtonKind::Outlined, look::ControlSize::Small, "Open").icon(IconName::ArrowUpRight)
}

#[derive(IntoElement)]
#[must_use]
pub struct CallLine {
    id: ElementId,
    icon: IconName,
    title: SharedString,
    title_marks: Marks,
    pub(super) parts: Vec<Part>,
    preview: Option<Preview>,
    /// Whether the line shows its call's output itself, so a failure's whole text isn't added under it.
    pub(super) shows_output: bool,
    /// A failure with output still opens under `drawn`.
    pub(super) opens: bool,
    open: bool,
    on_toggle: Option<OnToggle>,
    /// It always shows, so the way it offers is seen before the pointer finds it.
    pub(super) action: Option<look::Button>,
    /// Under touch, when it isn't the title.
    copies: Option<SharedString>,
    /// What an assistive app calls one that doesn't open, when it isn't its title and its notes.
    label: Option<SharedString>,
    /// The transcript's, which places every line's text, made once as the transcript is drawn.
    line_text: Option<LineText>,
}

type OnToggle = Rc<dyn Fn(&mut App)>;

/// A line's preview, shown on a device that has hover. It stays while the pointer is on it, so what it holds can be
/// scrolled.
pub(in crate::rows) type Preview = Rc<dyn Fn(&mut Window, &mut App) -> AnyView>;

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

impl CallLine {
    /// Open, so what the call did shows under it, with its chevron down and no preview.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// When false, it's drawn still, with no chevron under the pointer and nothing lit, since there's nothing to open.
    pub fn opens(mut self, opens: bool) -> Self {
        self.opens = opens;
        self
    }

    /// What a click does, which is to open or close it. Without one, a click does nothing.
    pub fn on_toggle(mut self, on_toggle: impl Fn(&mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(on_toggle));
        self
    }

    /// Words in a pill, such as a command.
    pub fn pill(self, words: impl Into<SharedString>) -> Self {
        self.marked_pill(words, Marks::default())
    }

    /// It gives way once the summary has, cutting off its name.
    pub fn chip(self, chip: look::Chip) -> Self {
        self.part(Part::Chip(chip.gives_way()))
    }

    pub fn badge(self, badge: look::Badge) -> Self {
        self.part(Part::Badge(badge))
    }

    /// Faint, in code's type.
    pub fn code(self, text: impl Into<SharedString>) -> Self {
        self.part(Part::Code(text.into()))
    }

    /// Faint, and never cut off, such as when it happened.
    pub fn note(self, text: impl Into<SharedString>) -> Self {
        self.part(Part::Note(text.into()))
    }

    /// Faint, cut off with an ellipsis where the line ends.
    pub fn summary(self, text: impl Into<SharedString>) -> Self {
        self.part(Part::Summary(text.into()))
    }

    /// The lines a change added and removed.
    pub fn counts(self, added: usize, removed: usize) -> Self {
        self.part(Part::Counts(Counts { added, removed }))
    }

    /// A button at its end, such as Open, which shows only its icon in a compact layout, so the line keeps the room.
    pub fn action(mut self, action: look::Button) -> Self {
        self.action = Some(action.only_its_icon_when_compact());
        self
    }

    /// Has a long press copy `text` under touch, rather than the line's title, which every other line copies.
    pub fn copies(mut self, text: impl Into<SharedString>) -> Self {
        self.copies = Some(text.into());
        self
    }

    /// What an assistive app calls one that doesn't open, which is otherwise its title and its notes.
    pub fn accessibility_label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub(in crate::rows) fn found(mut self, toggle: &Toggle) -> Self {
        self.title_marks = toggle.marks(Text::Title, &self.title);
        self
    }

    pub(in crate::rows) fn shows_output(mut self, shows: bool) -> Self {
        self.shows_output = shows;
        self
    }

    pub(in crate::rows) fn preview(mut self, preview: Preview) -> Self {
        self.preview = Some(preview);
        self
    }

    /// A pill with what a find marked in its words.
    pub(in crate::rows) fn marked_pill(self, words: impl Into<SharedString>, marks: Marks) -> Self {
        self.part(Part::Pill(words.into(), marks))
    }

    fn part(mut self, part: Part) -> Self {
        self.parts.push(part);
        self
    }

    /// Places its text as `line_text` says, the one the transcript makes for every line, rather than making another.
    pub(in crate::rows) fn placed_with(mut self, line_text: &LineText) -> Self {
        self.line_text = Some(line_text.clone());
        self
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
    /// first, and then the title, which still takes at most most of what's left, as [`title`] says. In a compact
    /// layout, what follows what the line names goes on the rows under it.
    fn fill(
        self,
        frame: Stateful<Div>,
        lead: impl IntoElement,
        title: impl IntoElement,
        line_text: &LineText,
        window: &Window,
        cx: &App,
    ) -> Stateful<Div> {
        if look::Width::of(window) == look::Width::Compact {
            return self.fill_two_rows(frame, lead, title, line_text, window, cx);
        }
        let title = self::title(title, !self.parts.is_empty(), line_text);
        let parts = runs(self.parts, line_text, cx);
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

impl RenderOnce for CallLine {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let line_text = self.line_text.take().unwrap_or_else(|| LineText::new(window, cx));
        let title = find::marked(self.title.clone(), &self.title_marks, &[], None);
        let copies = self.copies.take().unwrap_or_else(|| self.title.clone());
        let (frame, lead) = if self.opens {
            let (open, on_toggle) = (self.open, self.on_toggle.take());
            let on_click = move |cx: &mut App| {
                if let Some(on_toggle) = &on_toggle {
                    on_toggle(cx);
                }
            };
            // Under touch there's no preview, and a tap opens the line to what it would show.
            let preview = self.preview.take().filter(|_| !open);
            let frame = opening(self.id.clone(), self.title.clone(), open, on_click, window, cx)
                .when_some(preview, |d, preview| d.previews(move |window, cx| preview(window, cx), window));
            (frame, lead(glyph(self.icon, window, cx), look::Size::Inline.width(window), open, window, cx))
        } else {
            let label = self.label.take().unwrap_or_else(|| self.still_label().into());
            let frame = frame(window).id(self.id.clone()).role(Role::Label).aria_label(label);
            (frame, still_icon(self.icon, window, cx))
        };
        self.fill(frame, lead, title, &line_text, window, cx).test_support().copied_by_a_long_press(copies, window)
    }
}

/// The title, cut off with an ellipsis where it doesn't fit. When something follows it on its row, it takes at most
/// most of the row, so what follows has room, and alone, the whole row.
pub(super) fn title(title: impl IntoElement, followed: bool, line_text: &LineText) -> impl IntoElement {
    let title = div().id("title").overflow_hidden().text_ellipsis().child(title);
    let title = if followed { title.flex_none().max_w(relative(TITLE_BESIDE_PARTS)) } else { title.min_w_0() };
    line_text.body.set(title).test_support()
}

/// Each part, with words beside words a word's space apart rather than a part's, so they read as one sentence.
pub(super) fn runs(parts: Vec<Part>, line_text: &LineText, cx: &App) -> Vec<AnyElement> {
    grouped(parts).into_iter().map(|run| together(run, line_text, cx)).collect()
}

/// The parts, with words beside words in one run.
pub(super) fn grouped(parts: Vec<Part>) -> Vec<Vec<Part>> {
    let mut runs: Vec<Vec<Part>> = Vec::new();
    for part in parts {
        match runs.last_mut() {
            Some(run) if part.is_words() && run.last().is_some_and(Part::is_words) => run.push(part),
            _ => runs.push(vec![part]),
        }
    }
    runs
}

/// A part on its own, or words beside each other, which give way as a summary among them does.
pub(super) fn together(mut run: Vec<Part>, line_text: &LineText, cx: &App) -> AnyElement {
    if run.len() == 1 {
        return run.remove(0).render(line_text, cx);
    }
    let gives_way = run.iter().any(|part| matches!(part, Part::Summary(_)));
    h_flex()
        .gap(look::Space::XSmall)
        .min_w_0()
        .map(|words| if gives_way { words.flex_shrink(SUMMARY_GIVES_WAY) } else { words.flex_none() })
        .children(run.into_iter().map(|part| part.render(line_text, cx)))
        .into_any_element()
}

impl Part {
    /// Words, which read on into words beside them.
    fn is_words(&self) -> bool {
        matches!(self, Part::Note(_) | Part::Summary(_))
    }

    /// Code, a note, a summary and counts go on the title's baseline. A pill and a chip are shapes, so they're centred.
    pub(super) fn render(self, line_text: &LineText, cx: &App) -> AnyElement {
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
                .set(
                    div()
                        .flex_shrink(SUMMARY_GIVES_WAY)
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .text_color(colors.text_faint)
                        .child(text),
                )
                .into_any_element(),
            Part::Counts(Counts { added, removed }) => {
                look::lines_changed(look::LinesKind::Plain, added, removed).placed(&line_text.code).into_any_element()
            }
        }
    }
}

/// The start of the first line of `text`, without the marks for code and emphasis, which the line can't draw.
fn start(text: &str) -> String {
    first_line(text).chars().filter(|c| !matches!(c, '`' | '*')).take(START_CHARS).collect()
}

/// The start of what a line opens to, such as a thought, for its summary, which shows only while the line's closed,
/// since opened, all of it is under the line.
pub(in crate::rows) fn start_while_closed(text: &str, open: bool) -> Option<String> {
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
