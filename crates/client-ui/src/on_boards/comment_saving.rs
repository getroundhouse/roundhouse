//! File and Diff share the workspace’s current comment draft.

use gpui_kit::assets::IconName;
use gpui_kit::base::Tabs;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{AnyView, App, IntoElement as _, ParentElement as _, Styled as _, Window, div};
use look::on_boards::Undecided;
use look::{
    BarKind, BarSize, ButtonKind, ControlSize, FieldNote, IconSize, IconSizing as _, LineText, Lined as _, Signal,
    Space, TabWidth, Type, Work,
};

use crate::line_comment::{self, State};
use crate::recovery::warning;
use crate::sidebar::WorkspaceRow;

const QUESTION: &str = "If two trains leave at the same time, which one do we show?";
const EDIT: &str = "Does the station display still need the first train of the day? Check the weekend timetable too.";

#[derive(Clone, Copy)]
pub enum CommentSave {
    Adding,
    Refused,
    TimedOut,
    Editing,
    EditTimedOut,
    Deleted,
}

pub fn comment_save(save: CommentSave) -> Undecided {
    Undecided::new(move |window, cx| {
        let editing = matches!(save, CommentSave::Editing | CommentSave::EditTimedOut);
        let removed = editing || matches!(save, CommentSave::Deleted);
        let (words, lines) = if removed { (EDIT, "Removed lines 23–25") } else { (QUESTION, "Lines 23–27") };
        let note = match save {
            CommentSave::Adding | CommentSave::Editing => None,
            CommentSave::Refused => Some(FieldNote::Error("Couldn’t save this comment.".into())),
            CommentSave::TimedOut | CommentSave::EditTimedOut => Some(line_comment::timeout(editing)),
            CommentSave::Deleted => {
                Some(FieldNote::Warning("The original was deleted. You can add a new comment.".into()))
            }
        };
        let (cancel, save_button) = line_comment::draft_buttons(editing, false);
        let actions =
            if note.is_none() { line_comment::saving() } else { line_comment::draft_actions(cancel, save_button) };
        let line = Type::Body.default_lines(window).floor();
        let text = div().line_height(line).min_h(line * 3.0).child(words);
        let body = v_flex().gap(Space::Small).child(text).children(note);
        let card = line_comment::frame(State::Unfocused, body, lines.into(), actions, window, cx);
        let original = matches!(save, CommentSave::EditTimedOut).then(|| {
            let (add, more) = line_comment::saved_buttons("add-original", "more");
            let actions = h_flex().gap(Space::XSmall).child(add).child(more);
            let words = div().child("Does the station display still need the first train of the day?");
            line_comment::frame(State::Saved, words, lines.into(), actions, window, cx)
        });
        let band = v_flex().gap(Space::Medium).px(Space::Large).child(card).children(original);
        let row = div().w_full().bg(look::colors(cx).pane);
        if matches!(save, CommentSave::Editing) {
            row.flex().child(div().flex_1().min_w_0().child(band)).child(div().flex_1().line_left(cx))
        } else if removed {
            row.line_right(cx).child(band)
        } else {
            row.child(band)
        }
        .into_any_element()
    })
}

type ShowTip = fn(&'static str, Option<&'static str>, &mut Window, &mut App) -> AnyView;

pub fn comment_wait(show: ShowTip) -> Undecided {
    Undecided::new(move |window, cx| {
        show("Still saving the comment on removed lines 23–25.", None, window, cx).into_any_element()
    })
}

pub fn comment_tabs() -> Undecided {
    Undecided::new(move |window, cx| {
        let close = |id| look::icon_button(id, ButtonKind::Borderless, ControlSize::Small, IconName::Close);
        let file = look::tab("file", "model.rs", TabWidth::Even)
            .mark(Icon::new(IconName::File).sized(IconSize::Large, window))
            .replaced()
            .after(warning(window, cx))
            .closes(close("close-file"));
        let chat = look::tab("chat", "Untitled", TabWidth::Even)
            .mark(look::chat_mark(Signal::Idle, look::Size::Inline, cx))
            .showing(true)
            .closes(close("close-chat"));
        let add = look::icon_button("new", ButtonKind::Borderless, ControlSize::Regular, IconName::Plus);
        look::bar(BarKind::Tabs, BarSize::Regular)
            .child(Tabs::new("tabs").flex().h_full().child(file).child(chat))
            .child(add)
            .into_any_element()
    })
}

pub fn comment_workspace() -> Undecided {
    Undecided::new(move |window, cx| {
        let button = look::glyph_button("details", ButtonKind::Borderless, ControlSize::Small, warning(window, cx))
            .accessibility_label("Comment save timed out in alder. Show details")
            .keeps_its_press();
        let row = WorkspaceRow {
            id: "alder".into(),
            name: "alder".into(),
            project: None,
            mark: (Signal::Idle, Work::NoPr),
            needs_a_look: false,
            selected: false,
            end: Some(button.into_any_element()),
        };
        div()
            .line_right(cx)
            .bg(look::colors(cx).sidebar)
            .px(Space::Small)
            .child(row.draw(&LineText::new(window, cx), cx))
            .into_any_element()
    })
}

pub fn comment_details() -> Undecided {
    Undecided::new(move |window, cx| {
        let actions = h_flex()
            .justify_end()
            .gap(Space::Small)
            .child(look::button("copy", ButtonKind::Quiet, ControlSize::Small, "Copy text"))
            .child(look::button("show", ButtonKind::Outlined, ControlSize::Small, "Show comment"));
        line_comment::details(
            "Comment save timed out",
            "src/model.rs · Lines 23–27".into(),
            QUESTION,
            actions,
            window,
            cx,
        )
        .into_any_element()
    })
}
