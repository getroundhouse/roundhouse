use std::ops::Range;

use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, Context, CursorStyle, Div, DragMoveEvent, Empty, InteractiveElement as _,
    IntoElement, ParentElement as _, Pixels, Render, Stateful, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, div, point, px,
};
use look::Hand as _;
use look::motion::ScrollingOn;
use protocol::client::sidebar::{Edit, SectionId};
use protocol::model::{Project, ProjectId};

use super::super::fold::Drawn;
use super::super::{GROUP_GAP, Heights, Kept, LINE_GAP, Line};
use crate::app::AppView;
use crate::reorder;

const AROUND: look::Space = look::Space::XSmall;
/// How near the list's top or bottom a held group scrolls it on. Inside the list, since a group held past its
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

/// Leaving out the gap below, so a reach doesn't depend on where the group is.
pub(in super::super) fn groups<K>(
    resting: &[Line],
    places: &[Pixels],
    id: impl Fn(usize) -> K,
    heights: Heights,
) -> Vec<(K, Range<Pixels>)> {
    let rows = resting.iter().enumerate().filter_map(|(at, line)| match *line {
        Line::Project(index) | Line::Section(index) => Some((id(index), at)),
        Line::Workspace(_) | Line::Creating(_) | Line::Automatic(_) | Line::Empty(_) => None,
    });
    let reach = |(id, row): (K, usize)| {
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

/// Where the dragged group goes: after every other group whose middle `top` is past, in the list without the
/// dragged one, so it can't go back and forth under a pointer that's holding still.
pub(in super::super) fn slot(groups: &[Range<Pixels>], dragged: usize, top: Pixels) -> usize {
    let others = groups.iter().enumerate().filter(|&(at, _)| at != dragged).map(|(_, reach)| reach.end - reach.start);
    let middle = |reach: &Range<Pixels>| reach.start + (reach.end - reach.start) / 2.0;
    stack(others, groups[0].start).iter().filter(|reach| middle(reach) <= top).count()
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Dragged {
    Project(ProjectId),
    Section(SectionId),
}

impl Dragged {
    pub(in super::super) fn matches(&self, line: Line, app: &AppView) -> bool {
        match (self, line) {
            (Self::Project(id), Line::Project(i)) => &app.records().projects()[i].id == id,
            (Self::Section(id), Line::Section(i)) => &app.sidebar.sections.sections[i].id == id,
            _ => false,
        }
    }
}

pub(in super::super) fn heading(row: Stateful<Div>, group: Dragged, cx: &Context<AppView>) -> Stateful<Div> {
    let this = cx.weak_entity();
    row.grab().on_drag(group, move |group, grip, _, cx| {
        let _ = this.update(cx, |app, cx| {
            app.sidebar.dragging = Some(Dragging::held(group.clone(), grip.y));
            cx.notify();
        });
        cx.new(|_| group.clone())
    })
}

/// The group's own lines follow the pointer.
impl Render for Dragged {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

pub(crate) struct Dragging {
    pub(in super::super) group: Dragged,
    pub(in super::super) rows: Range<usize>,
    pub(super) grip: Pixels,
    /// The list previews the move. Only the release changes settings or sends an edit.
    target: Option<usize>,
    /// Its row's top, down the list. `None` until the pointer moves.
    pub(super) top: Option<Pixels>,
    pub(super) held: bool,
}

/// Where the pointer last was while it dragged something over the list, for the list to scroll on under it.
#[derive(Default)]
pub(crate) struct Over {
    /// Its height in the window and the list's box, as of its last move while the list was drawn.
    pointer: Option<(Pixels, Bounds<Pixels>)>,
    scrolling: ScrollingOn,
}

impl Dragging {
    fn held(group: Dragged, grip: Pixels) -> Self {
        Self { group, rows: 0..0, grip, target: None, top: None, held: true }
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

impl AppView {
    /// Move the contiguous block, leaving the fixed headings on either side alone.
    pub(in super::super) fn preview_group_move(&self, lines: &mut [Line]) {
        let Some(drag) = &self.sidebar.dragging else { return };
        let Some(to) = drag.target else { return };
        let mut starts = lines
            .iter()
            .enumerate()
            .filter_map(|(at, line)| matches!(line, Line::Project(_) | Line::Section(_)).then_some(at));
        let Some(from) = lines.iter().position(|&line| drag.group.matches(line, self)) else { return };
        let Some(target) = starts.nth(to) else { return };
        let block = with_its_workspaces(lines, from, |&line| line);
        if target < from {
            lines[target..block.end].rotate_right(block.len());
        } else if target > from {
            let end = with_its_workspaces(lines, target, |&line| line).end;
            lines[from..end].rotate_left(block.len());
        }
    }
}

impl Kept {
    /// Returns how far its lines reach as drawn, which the surface under them covers.
    pub(in super::super) fn carry(
        &mut self,
        lines: &mut [Drawn],
        row: Option<usize>,
        heights: Heights,
    ) -> Option<Range<Pixels>> {
        let dragging = self.dragging.as_mut()?;
        let Some(row) = row else {
            self.dragging = None;
            return None;
        };
        let its = with_its_workspaces(lines, row, |drawn| drawn.line);
        dragging.rows = its.clone();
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
    /// A group, or a workspace on its way to another section.
    pub(in super::super) fn drag_over<T>(
        &mut self,
        event: &DragMoveEvent<T>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.set_active_drag_cursor_style(CursorStyle::ClosedHand, window);
        self.sidebar.over.pointer = Some((event.event.position.y, event.bounds));
        cx.notify();
    }

    /// Lets go of a dropped group, scrolls under a drag and follows the pointer. It goes before the lines are worked
    /// out, since it can change the order, and on each frame rather than as the pointer moves, since the list scrolls
    /// on under a pointer that holds still.
    pub(in super::super) fn keep_up_with_a_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.release_group(cx);
        self.scroll_under_a_drag(window, cx);
        self.follow_the_pointer();
    }

    fn release_group(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.sidebar.dragging.as_mut().filter(|d| d.held && !cx.has_active_drag()) else { return };
        drag.held = false;
        let groups = &self.sidebar.groups;
        let Some(at) = groups.iter().position(|(id, _)| *id == drag.group) else { return };
        let rest = &groups[at].1;
        if let Some(top) = drag.top {
            self.sidebar.places.slide_back(rest, top - rest.start, cx);
        }
        if drag.target.is_none() {
            return;
        }
        match drag.group.clone() {
            Dragged::Project(_) => {
                let order = groups
                    .iter()
                    .filter_map(|(group, _)| match group {
                        Dragged::Project(id) => Some(id.clone()),
                        Dragged::Section(_) => None,
                    })
                    .collect();
                crate::settings::change(cx, |settings| settings.project_order = merged(order, &settings.project_order));
            }
            Dragged::Section(id) => {
                let before = groups.get(at + 1).and_then(|(group, _)| match group {
                    Dragged::Section(id) => Some(id.clone()),
                    Dragged::Project(_) => None,
                });
                self.edit_sidebar(Edit::Reorder { id, before }, cx);
            }
        }
    }

    fn scroll_under_a_drag(&mut self, window: &mut Window, cx: &App) {
        if !cx.has_active_drag() {
            self.sidebar.over = Over::default();
        }
        let (now, offset) = (cx.background_executor().now(), self.sidebar_scroll.offset());
        let furthest = -self.sidebar_scroll.max_offset().y;
        let Over { pointer: Some((y, list)), scrolling } = &mut self.sidebar.over else { return };
        let y = *y;
        let near = list.top() + NEAR_THE_EDGE..list.bottom() - NEAR_THE_EDGE;
        let further = if y < near.start { offset.y < px(0.0) } else { offset.y > furthest };
        if !further {
            *scrolling = ScrollingOn::default();
        } else if let Some(by) = scrolling.by(y, near, now) {
            self.sidebar_scroll.set_offset(point(offset.x, (offset.y - by).clamp(furthest, px(0.0))));
            window.request_animation_frame();
        }
    }

    fn follow_the_pointer(&mut self) {
        let scrolled = self.sidebar_scroll.offset().y;
        let Kept { groups, dragging, over, .. } = &mut self.sidebar;
        let Some(dragging) = dragging.as_mut().filter(|dragging| dragging.held) else { return };
        let (Some((y, area)), Some(from)) = (over.pointer, groups.iter().position(|(id, _)| *id == dragging.group))
        else {
            return;
        };
        let reaches: Vec<Range<Pixels>> = groups.iter().map(|(_, reach)| reach.clone()).collect();
        let first = reaches[0].start;
        let last = reaches[reaches.len() - 1].end - (reaches[from].end - reaches[from].start);
        let top = (y - area.top() - LINE_GAP.size() - scrolled - dragging.grip).clamp(first, last.max(first));
        dragging.top = Some(top);
        let to = slot(&reaches, from, top);
        if to != from {
            dragging.target = Some(to);
        }
    }
}
