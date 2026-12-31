//! The bent tick is a separate destination below the last prompt. It never takes a prompt's slot.
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AvailableSpace, ElementId, Hsla, InteractiveElement, IntoElement, LineCap, LineJoin,
    ParentElement, PathBuilder, PathStyle, Pixels, Role, StatefulInteractiveElement, Styled, TestSupportExt as _,
    canvas, div, point, px,
};
use look::{InRegion as _, Region};

use super::hover::Hover;
use super::input;
use super::milestones::{Kind, Line, PromptSender};
use super::position::small;
use super::ticks::{Jumps, Tick, look};
use crate::list::Reading;

pub(super) const END_HEIGHT: Pixels = px(20.0);
/// How many ticks' room the outline takes at least, so one or two are as easy to rest on as three.
pub(super) const FEWEST_TICKS_TALL: f32 = 3.0;
const TICK_HEIGHT: Pixels = px(3.0);
/// One pixel taller than a solid tick so the hollow center stays distinct.
const OUTLINED_TICK_HEIGHT: Pixels = px(4.0);
/// A different shape from a tick's, so it reads as neither a prompt nor a gap.
const DOT: Pixels = px(4.0);
const FADED: f32 = 0.35;
pub(super) const RIGHT: Pixels = px(8.0);
/// Keep the centre of each tick clear of Copy, which reaches to 16 px from the pane edge.
const POINTER_WIDTH: Pixels = px(14.0);

pub(super) fn draw(lines: Rc<[Line]>, jumps: Jumps, at: usize, reading: Reading, touch: bool, cx: &App) -> AnyElement {
    let state = jumps.hover.read(cx);
    let pos = state.pos;
    let height = pos.pitch * small(pos.slots()).max(FEWEST_TICKS_TALL);
    if !state.open || touch {
        let latest = if state.open { pos.latest } else { !touch && matches!(reading, Reading::End) };
        let focus = if state.open { pos.focus } else { at };
        return strip(lines, jumps, height, touch, (!latest).then_some(focus), cx);
    }
    // The list measures the rows under the pointer in prepaint. Read its results in the same frame.
    canvas(
        move |bounds, window, cx| {
            let pos = jumps.hover.read(cx).pos;
            let mut rail = strip(lines, jumps, height, false, (!pos.latest).then_some(pos.focus), cx);
            rail.layout_as_root(bounds.size.map(AvailableSpace::Definite), window, cx);
            rail.prepaint_at(bounds.origin, window, cx);
            rail
        },
        |_, mut rail, window, cx| rail.paint(window, cx),
    )
    .w(POINTER_WIDTH)
    .h(height)
    .into_any_element()
}

fn strip(lines: Rc<[Line]>, jumps: Jumps, height: Pixels, touch: bool, focus: Option<usize>, cx: &App) -> AnyElement {
    let state = jumps.hover.read(cx);
    let pos = state.pos;
    let shown = pos.first..pos.first + pos.slots();
    let prompts = lines.iter().filter(|line| line.is_prompt()).count();
    let show_end = !touch && state.shows_end();
    // One or two ticks are centred in a larger target. Keep the same pitch to the bent tick.
    let end_top = height / 2.0 + pos.half();
    let target = if show_end { end_top + END_HEIGHT } else { height };
    let marks = shown.clone().map(|ix| {
        let kind = focus.map_or(Tick::Plain, |at| look(ix, at, &shown, lines.len()));
        let strength = opacity(state, &shown, lines.len(), ix, kind, touch);
        let color = ink(state, ix, kind, touch, cx);
        tick(&lines[ix], prompts, kind, pos.pitch, touch, color, strength)
    });
    div()
        .region(Region::Outline)
        .role(Role::ListBox)
        .aria_label("Prompts")
        .relative()
        .flex()
        .flex_col()
        .justify_center()
        .w(if touch { px(44.0) } else { POINTER_WIDTH })
        .h(height)
        .block_mouse_except_scroll()
        .cursor_pointer()
        .children(marks)
        .when(show_end, |d| d.child(end_tick(end_top, pos.pitch, state.open, focus.is_none(), cx)))
        .child(
            div()
                .absolute()
                .top_0()
                .right_0()
                .w_full()
                .h(target)
                .cursor_pointer()
                .block_mouse_except_scroll()
                .child(input::rail(jumps, lines, height)),
        )
        .into_any_element()
}

/// With the list open, the fade starts as soon as a prompt is clipped, even if its tick still fits.
fn opacity(state: &Hover, shown: &Range<usize>, count: usize, ix: usize, kind: Tick, touch: bool) -> f32 {
    if touch {
        return if kind == Tick::Faded { FADED } else { 1.0 };
    }
    if kind == Tick::BeingRead {
        return 1.0;
    }
    let (above, below) =
        if state.open { state.cut } else { (f32::from(shown.start > 0), f32::from(shown.end < count)) };
    let falloff = |distance| match distance {
        0 => 0.77,
        1 => 0.47,
        2 => 0.17,
        _ => 0.0,
    };
    1.0 - (above * falloff(ix - shown.start)).max(below * falloff(shown.end - 1 - ix))
}

#[expect(clippy::disallowed_methods, reason = "fade each mark in proportion to how much of its row is visible")]
fn ink(state: &Hover, ix: usize, kind: Tick, touch: bool, cx: &App) -> Hsla {
    let colors = look::colors(cx);
    match kind {
        Tick::BeingRead if state.open => colors.current,
        Tick::BeingRead => colors.text,
        Tick::Plain | Tick::Faded if state.open && !touch => {
            colors.pane.blend(colors.text_faint.opacity(0.8)).blend(colors.text_muted.opacity(state.visibility(ix)))
        }
        Tick::Plain | Tick::Faded => colors.text_faint,
    }
}

fn tick(line: &Line, prompts: usize, look: Tick, pitch: Pixels, touch: bool, color: Hsla, strength: f32) -> AnyElement {
    let width = |number: usize| {
        if look == Tick::BeingRead {
            px(17.0)
        } else if number.is_multiple_of(5) {
            px(13.0)
        } else {
            px(10.0)
        }
    };
    let (id, label, mark) = match &line.kind {
        Kind::Prompt { number, sender: PromptSender::Person, .. } => {
            let tick = div().w(width(*number)).h(TICK_HEIGHT).bg(color);
            ("outline-tick", format!("Prompt {number} of {prompts}"), tick)
        }
        Kind::Prompt { number, sender: PromptSender::Chat(chip), .. } => {
            let tick = div().w(width(*number)).h(OUTLINED_TICK_HEIGHT).border(look::EDGE).border_color(color);
            let from = chip.as_ref().map_or("another chat", |chip| chip.name().as_str());
            ("outline-tick", format!("Prompt {number} of {prompts}, from {from}"), tick)
        }
        Kind::Compaction(compaction) => {
            ("outline-dot", crate::rows::compaction::who(compaction.by).to_string(), div().size(DOT).bg(color))
        }
        Kind::FreshContext(_) => ("outline-dot", crate::rows::REBUILT.to_string(), div().size(DOT).bg(color)),
    };
    div()
        .id(ElementId::Name(format!("{id}/{}", line.row).into()))
        .role(Role::ListBoxOption)
        .aria_label(label)
        .aria_selected(look == Tick::BeingRead)
        .h(pitch)
        .flex_none()
        .w_full()
        .flex()
        .items_center()
        .justify_end()
        .when(touch, |d| d.pr(RIGHT))
        .child(mark.flex_none().rounded_full().opacity(strength))
        .test_support()
        .into_any_element()
}

fn end_tick(top: Pixels, pitch: Pixels, open: bool, active: bool, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let ink = match (active, open) {
        (true, true) => colors.current,
        (true, false) => colors.text,
        (false, true) => colors.text_muted,
        (false, false) => colors.text_faint,
    };
    let mark = canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let width = 11.0;
            let stroke = 2.8;
            let dx = (width - stroke) / 2.0;
            let dy = dx * 0.27;
            let at = |x, y| point(bounds.right() - px(width / 2.0) + px(x), bounds.top() + pitch / 2.0 + px(y));
            let mut path = PathBuilder::stroke(px(stroke));
            if let PathStyle::Stroke(options) = &mut path.style {
                options.line_cap = LineCap::Round;
                options.line_join = LineJoin::Round;
            }
            path.move_to(at(-dx, -dy));
            path.line_to(at(0.0, dy));
            path.line_to(at(dx, -dy));
            if let Ok(path) = path.build() {
                window.paint_path(path, ink);
            }
        },
    );
    div()
        .id("outline-end")
        .role(Role::ListBoxOption)
        .aria_label("Jump to latest")
        .aria_selected(active)
        .absolute()
        .right_0()
        .top(top)
        .w(POINTER_WIDTH)
        .h(END_HEIGHT)
        .child(mark.absolute().inset_0())
        .test_support()
        .into_any_element()
}
