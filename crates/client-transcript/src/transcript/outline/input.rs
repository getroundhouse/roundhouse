//! Claim a finger on the rail before GPUI turns it into a pan. Everywhere else a pan and the wheel work alike.
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::{Icon, IconName};
use gpui_kit::{
    AnyElement, App, Entity, Hitbox, HitboxBehavior, IntoElement, MouseButton, MouseDownEvent, MouseExitEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, PathBuilder, ScrollEvent, Styled, TouchDragEvent, TouchPhase, Window,
    canvas, div, point,
};
use look::{IconSizing as _, Space};

use super::hover::Hover;
use super::{Jumps, Line};

/// Paint this listener before the transcript's capturing wheel handler.
pub(super) fn wheel(hover: Entity<Hover>) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                if !phase.capture() || !bounds.contains(&event.position) {
                    return;
                }
                hover.update(cx, |state, cx| {
                    let now = cx.background_executor().now();
                    let coasting = event.touch_phase != TouchPhase::Started
                        && state
                            .last_wheel
                            .is_some_and(|last| now.saturating_duration_since(last) < Duration::from_millis(120));
                    if state.open || coasting {
                        window.prevent_default();
                        cx.stop_propagation();
                        state.last_wheel = Some(now);
                    }
                    state.wheel(event.position, event.delta.pixel_delta(window.line_height()).y, cx);
                });
            });
        },
    )
    .absolute()
    .size_full()
    .into_any_element()
}

pub(super) fn rail(jumps: Jumps, lines: Rc<[Line]>, height: gpui_kit::Pixels) -> AnyElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hit, window, cx| {
            jumps.hover.update(cx, |h, _| {
                h.rail = bounds;
                h.rail.size.height = height;
            });
            touch(hit.clone(), jumps.clone(), lines.clone(), window);
            mouse(hit, jumps, lines, window);
        },
    )
    .absolute()
    .size_full()
    .into_any_element()
}

fn touch(hit: Hitbox, jumps: Jumps, lines: Rc<[Line]>, window: &mut Window) {
    window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
        if !phase.bubble() {
            return;
        }
        let hover = &jumps.hover;
        let state = hover.read(cx);
        let y = event.position.y - state.rail.center().y;
        if event.phase == TouchPhase::Started {
            if window.default_prevented() || !hit.is_hovered_at(event.start_position, window) {
                return;
            }
            hover.update(cx, |h, cx| h.begin(y, true, cx));
        } else if !state.touch || !state.pressed() {
            return;
        } else if event.phase == TouchPhase::Cancelled {
            hover.update(cx, Hover::close);
        } else {
            hover.update(cx, |h, cx| h.drag(y, cx));
            if event.phase == TouchPhase::Ended {
                jumps.release(&lines, cx);
            }
        }
        window.prevent_default();
        cx.stop_propagation();
    });
}

fn mouse(hit: Hitbox, jumps: Jumps, lines: Rc<[Line]>, window: &mut Window) {
    let hover = jumps.hover.clone();
    let rail = hit.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
        if phase.capture() && (event.pressed_button.is_none() || hover.read(cx).pressed()) {
            hover.update(cx, |h, cx| h.pointer(event.position, rail.is_hovered(window), cx));
        }
    });
    let hover = jumps.hover.clone();
    window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
        if phase.capture() && !hover.read(cx).touch {
            hover.update(cx, Hover::close);
        }
    });
    let hover = jumps.hover.clone();
    // A press on a tick belongs to it even while the scrollbar shows over the same edge.
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        if !phase.capture() || event.button != MouseButton::Left || !hit.is_hovered(window) {
            return;
        }
        hover.update(cx, |h, cx| h.begin(event.position.y - h.rail.center().y, false, cx));
        window.prevent_default();
        cx.stop_propagation();
    });
    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
        let state = jumps.hover.read(cx);
        if phase.capture() && event.button == MouseButton::Left && state.pressed() && !state.touch {
            if event.position.x < state.rail.left() - gpui_kit::px(8.0) && state.hit(event.position).is_none() {
                jumps.hover.update(cx, Hover::close);
            } else {
                jumps.release(&lines, cx);
            }
            window.prevent_default();
            cx.stop_propagation();
        }
    });
}

pub(super) fn latest(progress: f32, armed: bool, window: &Window, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let ink = colors.current;
    let icon = Icon::new(IconName::ChevronDown).sized(crate::rows::RULE_ICON, window).text_color(if armed {
        ink
    } else {
        colors.text_muted
    });
    let ring = canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            if progress <= 0.0 {
                return;
            }
            let mut path = PathBuilder::stroke(look::EDGE * 2.0);
            let radius = bounds.size.width / 2.0 - look::EDGE;
            for i in 0..=64u8 {
                let angle = std::f32::consts::TAU * f32::from(i) * progress / 64.0;
                let p = bounds.center() + point(radius * angle.sin(), -radius * angle.cos());
                if i == 0 {
                    path.move_to(p);
                } else {
                    path.line_to(p);
                }
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, ink);
            }
        },
    )
    .absolute()
    .size_full();
    div()
        .absolute()
        .bottom(Space::Small)
        .left(Space::Large)
        .size(look::ControlSize::Regular.height(window))
        .flex()
        .justify_center()
        .items_center()
        .rounded_full()
        .bg(colors.pane)
        .border(look::EDGE)
        .border_color(colors.control_edge)
        .child(ring)
        .child(icon)
        .into_any_element()
}
