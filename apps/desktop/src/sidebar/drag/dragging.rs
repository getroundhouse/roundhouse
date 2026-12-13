use std::iter;
use std::ops::Range;

use gpui_kit::{
    AnyElement, App, Bounds, Context, CursorStyle, DragMoveEvent, Empty, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Render, Styled as _, TestSupportExt as _, Window, div, point, px,
};
use look::motion::ScrollingOn;
use protocol::model::{Project, ProjectId};

use super::super::fold::Drawn;
use super::super::{GROUP_GAP, Heights, Kept, LIST_PAD, Line, LineId};
use crate::app::AppView;
use crate::reorder;
use crate::settings::Settings;

const AROUND: look::Space = look::Space::XSmall;
/// How near the list's top or bottom a held project scrolls it on. Inside the list, since a project held past its
/// edge is out of sight.
const NEAR_THE_EDGE: Pixels = px(24.0);

/// Those `order` names first, then any it doesn't, such as one added since, in the hub's order.
pub(in super::super) fn ordered(projects: &[Project], order: &[ProjectId]) -> Vec<usize> {
    let place = |project: &Project| order.iter().position(|id| *id == project.id).unwrap_or(usize::MAX);
    let mut ordered: Vec<usize> = (0..projects.len()).collect();
    ordered.sort_by_key(|&at| place(&projects[at]));
    ordered
}

/// The app can show several hubs, so the projects `saved` names that aren't in `dragged` keep their order after it.
pub(in super::super) fn merged(dragged: Vec<ProjectId>, saved: &[ProjectId]) -> Vec<ProjectId> {
    let others: Vec<ProjectId> = saved.iter().filter(|id| !dragged.contains(id)).cloned().collect();
    [dragged, others].concat()
}

/// Leaving out the gap below, so a reach doesn't depend on where the project is.
pub(in super::super) fn groups(
    resting: &[Line],
    places: &[Pixels],
    id: impl Fn(usize) -> ProjectId,
    heights: Heights,
) -> Vec<(ProjectId, Range<Pixels>)> {
    let rows = resting.iter().enumerate().filter_map(|(at, line)| match *line {
        Line::Project(project) => Some((id(project), at)),
        Line::Heading | Line::Workspace(_) | Line::Creating(_) => None,
    });
    let reach = |(id, row): (ProjectId, usize)| {
        let last = with_its_workspaces(resting, row, |&line| line).end - 1;
        (id, places[row]..places[last] + resting[last].height(heights))
    };
    rows.map(reach).collect()
}

pub(in super::super) fn stack(heights: impl IntoIterator<Item = Pixels>, top: Pixels) -> Vec<Range<Pixels>> {
    let mut top = top;
    let below = |height: Pixels| {
        let reach = top..top + height;
        top = reach.end + GROUP_GAP.size();
        reach
    };
    heights.into_iter().map(below).collect()
}

/// Where the dragged project goes: after every other project whose middle `top` is past, in the list without the
/// dragged one, so it can't go back and forth under a pointer that's holding still.
pub(in super::super) fn slot(groups: &[Range<Pixels>], dragged: usize, top: Pixels) -> usize {
    let others = groups.iter().enumerate().filter(|&(at, _)| at != dragged).map(|(_, reach)| reach.end - reach.start);
    let middle = |reach: &Range<Pixels>| reach.start + (reach.end - reach.start) / 2.0;
    stack(others, groups[0].start).iter().filter(|reach| middle(reach) <= top).count()
}

pub(in super::super) struct Dragged(pub(in super::super) ProjectId);

/// A drag of a project shows nothing under the pointer, since the project's own lines follow it.
impl Render for Dragged {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

pub(crate) struct Dragging {
    pub(in super::super) project: ProjectId,
    pub(super) grip: Pixels,
    /// Saved once it's let go, so the settings change once for a drag.
    pub(super) order: Option<Vec<ProjectId>>,
    /// Its row's top, down the list. `None` until the pointer moves.
    pub(super) top: Option<Pixels>,
    pub(super) held: bool,
    /// The pointer's height in the window and the list's box, as of its last move while the list was drawn.
    pub(super) pointer: Option<(Pixels, Bounds<Pixels>)>,
    pub(super) scrolling: ScrollingOn,
}

impl Dragging {
    pub(in super::super) fn held(project: ProjectId, grip: Pixels) -> Self {
        let scrolling = ScrollingOn::default();
        Self { project, grip, order: None, top: None, held: true, pointer: None, scrolling }
    }

    pub(in super::super) fn not_drawn(&mut self) {
        self.pointer = None;
        self.scrolling = ScrollingOn::default();
    }
}

fn with_its_workspaces<T>(lines: &[T], row: usize, line: impl Fn(&T) -> Line) -> Range<usize> {
    row..row + 1 + lines[row + 1..].iter().take_while(|&next| line(next).is_workspace()).count()
}

/// Drawn over the other rows, so it shows even while the row is out of sight.
pub(in super::super) fn surface_drawn(reach: &Range<Pixels>) -> reorder::Drawn {
    reorder::Drawn {
        top: reach.start - AROUND.size(),
        height: reach.end - reach.start + AROUND.size() * 2.0,
        above: true,
    }
}

pub(in super::super) fn surface(cx: &App) -> AnyElement {
    let lifted = look::over(cx).absolute().top_0().bottom_0().left(-AROUND.size()).right(-AROUND.size());
    div().id("dragged-project").size_full().child(lifted).test_support().into_any_element()
}

impl Kept {
    pub(in super::super) fn project_order<'a>(&'a self, settings: &'a Settings) -> &'a [ProjectId] {
        let dragged = self.dragging.as_ref().and_then(|dragging| dragging.order.as_deref());
        dragged.unwrap_or(&settings.project_order)
    }

    /// Returns how far its lines reach as drawn, which the surface under them covers.
    pub(in super::super) fn carry(
        &mut self,
        lines: &mut [Drawn],
        row: Option<usize>,
        heights: Heights,
    ) -> Option<Range<Pixels>> {
        let dragging = self.dragging.as_ref()?;
        let Some(row) = row else {
            self.dragging = None;
            return None;
        };
        let its = with_its_workspaces(lines, row, |drawn| drawn.line);
        let its = &mut lines[its];
        match dragging.top.filter(|_| dragging.held) {
            Some(top) => {
                let by = top - its[0].top;
                for drawn in its.iter_mut() {
                    drawn.top += by;
                }
            }
            None if !dragging.held && !its[0].moving => {
                self.dragging = None;
                return None;
            }
            None => {}
        }
        let last = its[its.len() - 1];
        Some(its[0].top..last.top + last.cut.unwrap_or_else(|| last.line.height(heights)))
    }
}

impl AppView {
    pub(in super::super) fn drag_project(
        &mut self,
        event: &DragMoveEvent<Dragged>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.set_active_drag_cursor_style(CursorStyle::ClosedHand, window);
        let Some(dragging) = self.sidebar.dragging.as_mut().filter(|dragging| dragging.held) else { return };
        dragging.pointer = Some((event.event.position.y, event.bounds));
        cx.notify();
    }

    /// Lets go of a dropped project, scrolls under a drag and follows the pointer. It goes before the lines are worked
    /// out, since it can change the order, and on each frame rather than as the pointer moves, since the list scrolls
    /// on under a pointer that holds still.
    pub(in super::super) fn keep_up_with_a_drag(&mut self, window: &mut Window, cx: &mut App) {
        self.let_go_of_a_project(cx);
        self.scroll_under_a_drag(window, cx);
        self.follow_the_pointer();
    }

    pub(super) fn let_go_of_a_project(&mut self, cx: &mut App) {
        let Some(dragging) = self.sidebar.dragging.as_mut().filter(|dragging| dragging.held && !cx.has_active_drag())
        else {
            return;
        };
        dragging.held = false;
        if let Some(order) = dragging.order.clone() {
            crate::settings::change(cx, |settings| settings.project_order = merged(order, &settings.project_order));
        }
        let (project, top) = (dragging.project.clone(), dragging.top);
        let rest = self.sidebar.groups.iter().find(|(id, _)| *id == project).map(|(_, reach)| reach.start);
        let (Some(top), Some(rest)) = (top, rest) else { return };
        let workspaces = self.records().workspaces().iter().filter(|w| w.project_id == project);
        let workspaces = workspaces.map(|w| LineId::Workspace(w.id.clone()));
        let its: Vec<LineId> = iter::once(LineId::Project(project.clone())).chain(workspaces).collect();
        for id in &its {
            self.sidebar.places.slide_back(id, top - rest, cx);
        }
    }

    pub(super) fn scroll_under_a_drag(&mut self, window: &mut Window, cx: &App) {
        let (now, offset) = (cx.background_executor().now(), self.sidebar_scroll.offset());
        let furthest = -self.sidebar_scroll.max_offset().y;
        let Some(dragging) = self.sidebar.dragging.as_mut().filter(|dragging| dragging.held) else { return };
        let Some((y, list)) = dragging.pointer else { return };
        let near = list.top() + NEAR_THE_EDGE..list.bottom() - NEAR_THE_EDGE;
        let further = if y < near.start { offset.y < px(0.0) } else { offset.y > furthest };
        if !further {
            dragging.scrolling = ScrollingOn::default();
        } else if let Some(by) = dragging.scrolling.by(y, near, now) {
            self.sidebar_scroll.set_offset(point(offset.x, (offset.y - by).clamp(furthest, px(0.0))));
            window.request_animation_frame();
        }
    }

    pub(super) fn follow_the_pointer(&mut self) {
        let scrolled = self.sidebar_scroll.offset().y;
        let Kept { groups, dragging, .. } = &mut self.sidebar;
        let Some(dragging) = dragging.as_mut().filter(|dragging| dragging.held) else { return };
        let (Some((y, area)), Some(from)) =
            (dragging.pointer, groups.iter().position(|(id, _)| *id == dragging.project))
        else {
            return;
        };
        let reaches: Vec<Range<Pixels>> = groups.iter().map(|(_, reach)| reach.clone()).collect();
        let first = reaches[0].start;
        let last = reaches[reaches.len() - 1].end - (reaches[from].end - reaches[from].start);
        let top = (y - area.top() - LIST_PAD.size() - scrolled - dragging.grip).clamp(first, last.max(first));
        dragging.top = Some(top);
        let to = slot(&reaches, from, top);
        if to != from {
            let mut order: Vec<ProjectId> = groups.iter().map(|(id, _)| id.clone()).collect();
            let moved = order.remove(from);
            order.insert(to, moved);
            dragging.order = Some(order);
        }
    }
}
