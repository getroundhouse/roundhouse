use std::rc::Rc;

use gpui_kit::component::IconName;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    ScrollHandle, Styled as _, Window, canvas, point, size,
};
use look::{ButtonKind, ControlSize, Space};
use protocol::model::Workspace;

use super::fold::Drawn;
use super::{Heights, LINE_GAP, LIST_PAD, Line};
use crate::app::AppView;

/// The list has clamped its scroll offset and measured both dividers by the time this sibling is prepainted.
/// Outside the scrolling element, the buttons can straddle its edges without being clipped.
pub(super) fn indicators(view: Entity<AppView>, lines: Rc<[Drawn]>) -> impl IntoElement {
    canvas(
        move |_, window, cx| {
            let app = view.read(cx);
            let scroll = app.sidebar_scroll.clone();
            let [above, below] = outside(app, &lines, Heights::of(window), cx);
            let mut buttons = Vec::new();
            if let Some(target) = above {
                buttons.push(button(&scroll, Edge::Above, target, window, cx));
            }
            if let Some(target) = below {
                buttons.push(button(&scroll, Edge::Below, target, window, cx));
            }
            buttons
        },
        |_, buttons, window, cx| {
            for mut button in buttons {
                button.paint(window, cx);
            }
        },
    )
    .absolute()
}

#[derive(Clone, Copy)]
enum Edge {
    Above,
    Below,
}

#[derive(Clone, Copy)]
struct Target {
    count: usize,
    center: Pixels,
}

fn outside(app: &AppView, lines: &[Drawn], heights: Heights, cx: &App) -> [Option<Target>; 2] {
    let scroll = &app.sidebar_scroll;
    let height = scroll.bounds().size.height;
    if scroll.max_offset().y == Pixels::ZERO || height <= Pixels::ZERO {
        return [None, None];
    }
    let top = -scroll.offset().y;
    let visible = top..top + height;
    let workspaces = app.records().workspaces();
    let unread =
        |w: &Workspace| client_core::marking::has_unread(w, app.records().sessions(&w.id), app.shows_unread(&w.id, cx));
    let (mut above, mut below) = (None, None);
    let mut count = |center: Pixels, n: usize| {
        let target = if center < top { &mut above } else { &mut below };
        let target = target.get_or_insert(Target { count: 0, center });
        target.count += n;
        // Rows can be sliding past one another, so the nearest needn't be first in the list.
        target.center = if center < top { center.max(target.center) } else { center.min(target.center) };
    };
    for drawn in lines {
        // A sliver of a row can show before its title does. Go by the middle of the title.
        let center = LINE_GAP.size() + drawn.top + drawn.line.height(heights) / 2.0;
        if visible.contains(&center) {
            continue;
        }
        match drawn.line {
            Line::Workspace(w) if !drawn.fold.collapsed() && unread(&workspaces[w]) => count(center, 1),
            Line::Project(at) | Line::Section(at) if drawn.fold.collapsed() => {
                let n = app.sidebar.counts[at].unread;
                if n > 0 {
                    count(center, n);
                }
            }
            _ => {}
        }
    }
    [above, below]
}

fn button(scroll: &ScrollHandle, edge: Edge, target: Target, window: &mut Window, cx: &mut App) -> AnyElement {
    let bounds = scroll.bounds();
    let gap = Space::XSmall.size();
    let (id, icon, direction, y) = match edge {
        Edge::Above => {
            // Keep the arrow on the navigation divider, clear of the project filter in the fixed toolbar.
            let divider = bounds.top() - Heights::of(window).heading - LIST_PAD.size();
            ("unread-above", IconName::ArrowUp, "above", divider - gap)
        }
        Edge::Below => ("unread-below", IconName::ArrowDown, "below", bounds.bottom() + gap),
    };
    let label = format!("{} unread", target.count);
    let said = format!("{label} {direction}");
    let scroll = scroll.clone();
    let jump = look::button(id, ButtonKind::Borderless, ControlSize::Small, label)
        .icon(icon)
        .accessibility_label(said)
        .keeps_its_press()
        .on_click(move |_, window, _| {
            let offset = bounds.size.height / 2.0 - target.center;
            scroll.set_offset(point(scroll.offset().x, offset.clamp(-scroll.max_offset().y, Pixels::ZERO)));
            window.refresh();
        });
    let mut button =
        look::over(cx).rounded_full().px(Space::XSmall).block_mouse_except_scroll().child(jump).into_any_element();
    let room = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
    let measured = button.layout_as_root(room, window, cx);
    // The right border belongs to the sidebar but is outside the scrolling list.
    let x = bounds.center().x + (look::EDGE - measured.width) / 2.0;
    button.prepaint_at(window.pixel_snap_point(point(x, y - measured.height / 2.0)), window, cx);
    button
}
