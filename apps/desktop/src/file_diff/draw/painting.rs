use super::super::FileDiff;
use super::super::annotations::{comment_card, draft_card};
use super::super::draft::LineAt;
use super::super::layout::{Fold, Row, STEP};
use super::super::selection::{DrawnLines, Selection};
use super::super::sides::Sides;
use super::code;
use crate::patch::LineKind;
use code::Code;
use gpui_kit::component::input::TextareaState;
use gpui_kit::component::{Icon, IconName, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Div, ElementId, Entity, Hsla, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Pixels, SharedString, StatefulInteractiveElement as _, Styled, TestSupportExt as _, WeakEntity,
    div, px,
};
use look::Lined as _;
use look::{Hand as _, IconSizing as _, Shaped as _, Typeset as _};
use protocol::model::{DiffComment, DiffSide};
use std::ops::Range;
use std::sync::Arc;
use written_counts::whole;

/// A small row's, taller than a line, so a fold reads as a band across the code rather than as a line of it.
pub(in super::super) const FOLD: look::RowSize = look::RowSize::Small;
/// The column between the line numbers and the code, which says how a line changed.
pub(in super::super) const SIGN: Pixels = px(16.);
const LINE: &str = "diff-line";

pub(in super::super) struct Drawing {
    pub(in super::super) sides: Arc<Sides>,
    pub(in super::super) path: SharedString,
    pub(in super::super) numbers: Pixels,
    pub(in super::super) gutter: Pixels,
    /// The line the comment being written is on, which stays marked.
    pub(in super::super) marked: Option<(DiffSide, u32)>,
    pub(in super::super) comments: Vec<DiffComment>,
    pub(in super::super) draft: Option<(Entity<TextareaState>, Entity<dictation_ui::Field>, bool)>,
    pub(in super::super) across: Pixels,
    pub(in super::super) selection: Option<Selection>,
    pub(in super::super) drawn: DrawnLines,
    pub(in super::super) view: WeakEntity<FileDiff>,
}

pub(in super::super) fn row(ix: usize, row: &Row, drawing: &Drawing, cx: &App) -> AnyElement {
    match row {
        Row::Line { kind, old, new } => line(ix, *kind, *old, *new, drawing, cx),
        Row::Pair { old, new, same } => h_flex()
            .w_full()
            .h(look::CodeLines::File.height())
            .typeset_code(cx)
            .child(half(ix, true, *old, *new, *same, drawing, cx))
            .child(half(ix, false, *new, *new, *same, drawing, cx).line_left(cx))
            .into_any_element(),
        Row::Fold(fold) => fold_row(fold, drawing, cx),
        Row::Comment(id) => match drawing.comments.iter().find(|comment| &comment.id == id) {
            Some(comment) => comment_card(comment.clone(), drawing.view.clone(), cx),
            None => div().into_any_element(),
        },
        Row::Draft => match &drawing.draft {
            Some((input, dictation, editing)) => draft_card(input, dictation, *editing, drawing.view.clone(), cx),
            None => div().into_any_element(),
        },
    }
}

fn line(ix: usize, kind: LineKind, old: Option<u32>, new: Option<u32>, drawing: &Drawing, cx: &App) -> AnyElement {
    let sides = &drawing.sides;
    // A line both sides have is drawn as the new side has it.
    let code = match (kind, old, new) {
        (LineKind::Removed, Some(old), _) => {
            Code { row: ix, old: true, line: sides.old.line(old), changed: sides.old.changed(old) }
        }
        (_, _, Some(new)) => Code { row: ix, old: false, line: sides.new.line(new), changed: sides.new.changed(new) },
        _ => Code { row: ix, old: false, line: None, changed: &[] },
    };
    // A comment on a line both sides have is on the new one, which is the one the agent will read.
    let at = match kind {
        LineKind::Removed => old.map(|old| (DiffSide::Old, old)),
        LineKind::Same | LineKind::Added => new.map(|new| (DiffSide::New, new)),
    };
    h_flex()
        .group(LINE)
        .w_full()
        .h(look::CodeLines::File.height())
        .typeset_code(cx)
        .when_some(background(kind, at, drawing, cx), Styled::bg)
        .child(number(old, drawing.numbers, cx))
        .child(number(new, drawing.numbers, cx))
        .child(changes(kind, &code, drawing, at, cx))
        .into_any_element()
}

/// `paired` is the new side's line of a row both sides have, which a comment on either goes on.
fn half(
    ix: usize,
    old_side: bool,
    line: Option<u32>,
    paired: Option<u32>,
    same: bool,
    drawing: &Drawing,
    cx: &App,
) -> Div {
    let half = div().w_1_2().h_full().min_w_0();
    let Some(number_) = line else { return half.bg(look::Strength::Strong.of(look::colors(cx).inset)) };
    let side = if old_side { &drawing.sides.old } else { &drawing.sides.new };
    let kind = match (same, old_side) {
        (true, _) => LineKind::Same,
        (false, true) => LineKind::Removed,
        (false, false) => LineKind::Added,
    };
    let at = match kind {
        LineKind::Same => paired.map(|new| (DiffSide::New, new)),
        LineKind::Removed => Some((DiffSide::Old, number_)),
        LineKind::Added => Some((DiffSide::New, number_)),
    };
    let changed = if same { &[][..] } else { side.changed(number_) };
    let code = Code { row: ix, old: old_side, line: side.line(number_), changed };
    half.child(
        h_flex()
            .group(LINE)
            .size_full()
            .when_some(background(kind, at, drawing, cx), Styled::bg)
            .child(number(line, drawing.numbers, cx))
            .child(changes(kind, &code, drawing, at, cx)),
    )
}

fn background(kind: LineKind, at: Option<(DiffSide, u32)>, drawing: &Drawing, cx: &App) -> Option<Hsla> {
    let colors = look::colors(cx);
    if at.is_some() && at == drawing.marked {
        return Some(colors.selection());
    }
    match kind {
        LineKind::Same => None,
        LineKind::Removed => Some(look::Strength::Soft.of(colors.removed)),
        LineKind::Added => Some(look::Strength::Soft.of(colors.added)),
    }
}

fn changes(kind: LineKind, code: &Code<'_>, drawing: &Drawing, at: Option<(DiffSide, u32)>, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let (sign, tint) = match kind {
        LineKind::Same => (" ", None),
        LineKind::Removed => ("−", Some(colors.removed)),
        LineKind::Added => ("+", Some(colors.added)),
    };
    let marked = at.is_some() && at == drawing.marked;
    // Placed from the start of what it's in, which is where the sign is.
    h_flex()
        .flex_1()
        .min_w_0()
        .h_full()
        .child(div().flex_none().w(SIGN).text_color(tint.unwrap_or(colors.text_muted)).child(sign))
        .child(self::code(code, tint.map(|tint| look::Strength::Strong.of(tint)), drawing, cx))
        .children(at.map(|at| add_button(at, marked, drawing, cx)))
        .into_any_element()
}

fn number(line: Option<u32>, width: Pixels, cx: &App) -> Div {
    let text = line.map(|line| SharedString::from(line.to_string()));
    div()
        .flex_none()
        .w(width)
        .pr(look::Space::Small)
        .text_right()
        .text_color(look::colors(cx).text_faint)
        .children(text)
}

fn add_button((side, line): (DiffSide, u32), marked: bool, drawing: &Drawing, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let (view, at) = (drawing.view.clone(), LineAt { path: drawing.path.clone(), side, line });
    let name = match side {
        DiffSide::Old => "old",
        DiffSide::New | DiffSide::Unknown => "new",
    };
    div()
        .id(ElementId::Name(format!("add-comment-{name}-{line}").into()))
        .test_support()
        .absolute()
        .top_0()
        .left_0()
        .size(look::CodeLines::File.height())
        .flex()
        .items_center()
        .justify_center()
        .corners(look::Corner::Control)
        .bg(colors.main)
        .text_color(colors.on_main)
        .hand()
        .when(!marked, |button| button.opacity(0.).group_hover(LINE, |button| button.opacity(1.)))
        .child(Icon::new(IconName::Plus).sized(look::IconSize::Small))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window, cx| {
            let _ = view.update(cx, |t, cx| t.start_comment(at.clone(), window, cx));
        })
        .into_any_element()
}

/// The arrows of [`arrows`] sit in the line numbers' column.
fn fold_row(fold: &Fold, drawing: &Drawing, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let lines = fold.old.end - fold.old.start;
    let start = fold.old.start;
    let arrows = arrows(fold).into_iter().map(|(id, icon, tooltip, opens)| {
        let view = drawing.view.clone();
        look::icon_button((id, start), look::ButtonKind::Borderless, look::ControlSize::Small, icon)
            .tooltip(tooltip)
            .on_click(move |_, _, cx| {
                let _ = view.update(cx, |t, cx| t.open(opens.clone(), cx));
            })
    });
    let said = unchanged(lines);
    h_flex()
        .w_full()
        .h(FOLD.height())
        .bg(colors.inset)
        .text_color(colors.text_muted)
        .child(h_flex().flex_none().w(drawing.gutter).justify_center().gap(BETWEEN_ARROWS).children(arrows))
        .child(div().pl(SIGN).typeset(look::Type::Detail).child(said))
        .into_any_element()
}

/// A fold's arrows, each with what it says while the pointer is on it and the lines it opens. They open [`STEP`] lines
/// at a time, up from the change below or down from the change above, or all of them at once when there are no more
/// than that between two changes. A fold that can't open has none.
pub(super) fn arrows(fold: &Fold) -> Vec<(&'static str, IconName, String, Range<u32>)> {
    let lines = fold.old.end - fold.old.start;
    let (start, end) = (fold.old.start, fold.old.end);
    let mut arrows = Vec::new();
    if fold.opens && !fold.top && !fold.end && lines <= STEP || fold.opens && fold.top && fold.end {
        arrows.push(("fold-all", IconName::ChevronsUpDown, format!("Show the {} lines", whole(lines)), start..end));
    } else if fold.opens {
        if !fold.top {
            let shown = lines.min(STEP);
            arrows.push((
                "fold-down",
                IconName::ChevronDown,
                format!("Show {} lines below", whole(shown)),
                start..start + shown,
            ));
        }
        if !fold.end {
            let shown = lines.min(STEP);
            arrows.push((
                "fold-up",
                IconName::ChevronUp,
                format!("Show {} lines above", whole(shown)),
                end - shown..end,
            ));
        }
    }
    arrows
}

/// What a fold's row says of the lines in it.
pub(super) fn unchanged(lines: u32) -> String {
    format!("{} unchanged line{}", whole(lines), if lines == 1 { "" } else { "s" })
}

pub(super) const BETWEEN_ARROWS: look::Space = look::Space::XSmall;

/// A fold's two arrows sit in the gutter, which in a split view is a side's one column of numbers, so that column is
/// at least as wide as both of them, apart.
pub(in super::super) fn gutter(highest: usize, split: bool) -> (Pixels, Pixels) {
    let numbers = numbers_width(highest);
    if split {
        let numbers = numbers.max(look::ControlSize::Small.height() * 2. + BETWEEN_ARROWS.size());
        (numbers, numbers)
    } else {
        (numbers, numbers * 2.)
    }
}

#[expect(clippy::cast_precision_loss, reason = "a line number has a handful of digits")]
fn numbers_width(lines: usize) -> Pixels {
    let digits = lines.max(1).to_string().len().max(3);
    px(digits as f32 * 8. + 20.)
}
