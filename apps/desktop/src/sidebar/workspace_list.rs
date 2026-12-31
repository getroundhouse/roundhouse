use std::ops::Range;
use std::rc::Rc;

use client_core::workspace_order::Sort;
use client_ui::sidebar::{Folds, HEADING_SIZE, ROW_SIZE, title_inset};
use fold::{Drawn, Laid};
use gpui_kit::component::{Icon, IconNamed, v_flex};
use gpui_kit::{
    AnyElement, App, Context, ElementId, Hsla, InteractiveElement as _, IntoElement, ParentElement, Pixels,
    StatefulInteractiveElement as _, Styled, TestSupportExt as _, Window, div, px,
};
use look::{IconSizing as _, LineText, Lined as _, Typeset as _};
use protocol::client::chat_lists::WorkspaceRow;
use protocol::model::{ProjectId, SectionId, WorkspaceId, WorkspaceStatus};

use super::drag::workspace::{self, Action, Targets};
use super::grouping::{Group, Order};
use super::{drag, fold, footer, grouping, heading, nav, project, row, sections, unread};
use crate::app::{AppView, Linking};
use crate::reorder;

pub(crate) const SORTS: [Sort; 2] = [Sort::LastActive, Sort::Oldest];

pub(super) const LINE_GAP: look::Space = look::Space::XSmall;
pub(super) const GROUP_GAP: look::Space = look::Space::Small;
pub(super) const LIST_PAD: look::Space = look::Space::Small;

/// A line of the sidebar's list, by where its record is in the app's lists, which can't change between the frame making
/// the lines and drawing them.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Line {
    Project(usize),
    Empty(usize),
    Automatic(Group),
    Section(usize),
    Workspace(usize),
    Creating(usize),
    Starting,
}

/// A workspace being made and the one made are one line, so its row takes the note's place.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(super) enum LineId {
    Project(ProjectId),
    Empty(ProjectId),
    Automatic(Group),
    Section(SectionId),
    Workspace(WorkspaceId),
    /// A line after the last project, so its workspaces fold away under something, as every project's do.
    End,
}

/// How tall each kind of line is in the window being drawn, asked of it once, so that placing the lines takes lengths
/// and needs no window.
#[derive(Clone, Copy)]
pub(super) struct Heights {
    pub(super) heading: Pixels,
    pub(super) row: Pixels,
}

impl Heights {
    /// A desk's, which the lengths the tests name add up from.
    #[cfg(test)]
    pub(super) const IN_TESTS: Self = Self { heading: px(28.0), row: px(36.0) };

    pub(super) fn of(window: &Window) -> Self {
        Self { heading: HEADING_SIZE.height(window), row: ROW_SIZE.height(window) }
    }
}

impl Line {
    pub(super) fn height(self, heights: Heights) -> Pixels {
        match self {
            Line::Automatic(_) | Line::Empty(_) => heights.heading,
            Line::Section(_) | Line::Project(_) | Line::Workspace(_) | Line::Starting | Line::Creating(_) => {
                heights.row
            }
        }
    }

    pub(super) fn is_workspace(self) -> bool {
        matches!(self, Line::Workspace(_) | Line::Starting | Line::Creating(_) | Line::Empty(_))
    }

    pub(super) fn id(self, app: &AppView) -> LineId {
        match self {
            Line::Automatic(group) => LineId::Automatic(group),
            Line::Section(s) => LineId::Section(app.sidebar.sections.sections[s].id.clone()),
            Line::Empty(r) => LineId::Empty(app.records().projects()[r].id.clone()),
            Line::Project(r) => LineId::Project(app.records().projects()[r].id.clone()),
            Line::Starting => app.starting.as_ref().map_or(LineId::End, |start| LineId::Workspace(start.id.clone())),
            Line::Workspace(w) | Line::Creating(w) => LineId::Workspace(app.records().workspaces()[w].id.clone()),
        }
    }

    pub(super) fn gap_before(self) -> Pixels {
        if self.is_workspace() { LINE_GAP.size() } else { GROUP_GAP.size() }
    }
}

pub(crate) struct Arranged {
    targets: Targets,
    pub(super) lines: Rc<[Drawn]>,
    pub(super) surface: Option<Range<Pixels>>,
    pub(super) end: Pixels,
}

#[cfg(any(test, feature = "testing"))]
impl AppView {
    // Rows can appear before the hub sends the pins and sections that decide which edits their menus offer.
    pub fn sidebar_editable(&self) -> bool {
        self.sidebar.editable
    }
}

/// Done on every frame, even while the sidebar is hidden, so a line that moved meanwhile is in place once it shows.
pub(crate) fn arrange(app: &mut AppView, window: &mut Window, cx: &mut Context<AppView>) -> Arranged {
    app.keep_up_with_a_drag(window, cx);
    let current = app.sidebar_data.current();
    app.sidebar.without_sections = matches!(current, Err(rrpc::Error::Unsupported));
    let current = current.ok().flatten();
    app.sidebar.editable = app.is_connected() && current.as_ref().is_some_and(|data| data.fresh);
    if !app.sidebar.editable || !cx.has_active_drag() {
        app.sidebar.workspace_drag = None;
    }
    app.sidebar.sections = current.map_or_default(|data| data.value);
    let prefs = app.sidebar_preferences(cx);
    let order = Order::new(app, prefs);
    let (mut lines, targets) = order.lines(app, prefs, cx);
    grouping::visible(app, &mut lines, &order, prefs, cx);
    let folds = fold::folds(&lines, |at| order.fold(at, app, prefs));
    let ids: Vec<LineId> = lines.iter().map(|line| line.id(app)).collect();
    // With those on their way under their project's row, so the order they're in holds until they're there.
    let shown = ids.iter().filter_map(|id| if let LineId::Workspace(id) = id { Some(id.clone()) } else { None });
    let shown = shown.collect();
    let rests = |at: usize| fold::rests(lines[at], folds[at]);
    let resting: Vec<Line> = (0..lines.len()).filter(|&at| rests(at)).map(|at| lines[at]).collect();
    let places = (ids.into_iter().enumerate()).filter(|&(at, _)| rests(at)).map(|(_, id)| id).chain([LineId::End]);
    let heights = Heights::of(window);
    let sizes = sizes(&resting, heights).into_iter().chain([px(0.0)]);
    let sent = app.sidebar.places.arrange(places.zip(sizes), window, cx);
    let group_id = |index: usize| {
        if order.layout == super::Layout::Sections {
            drag::Dragged::Section(app.sidebar.sections.sections[index].id.clone())
        } else {
            drag::Dragged::Project(app.records().projects()[index].id.clone())
        }
    };
    app.sidebar.groups = drag::groups(&resting, &sent.places, group_id, heights);
    reveal_new_section(app, order.layout, heights);
    let Laid { lines: mut drawn, end, settled } = fold::lay(&lines, &folds, &sent, heights);
    let dragged =
        app.sidebar.dragging.as_ref().and_then(|drag| drawn.iter().position(|row| drag.group.matches(row.line, app)));
    let surface = app.sidebar.carry(&mut drawn, dragged, heights);
    app.sidebar.folding.clear();
    app.sidebar.folding_sections.clear();
    for row in drawn.iter().filter(|row| row.fold.moving()) {
        match row.line {
            Line::Project(at) if !settled.contains(&at) => {
                let id = app.records().projects()[at].id.clone();
                app.sidebar.folding.insert(id);
            }
            Line::Section(at) if !settled.contains(&at) => {
                let id = app.sidebar.sections.sections[at].id.clone();
                app.sidebar.folding_sections.insert(id);
            }
            _ => {}
        }
    }
    app.sidebar.hold.showed(order, shown);
    Arranged { targets, lines: drawn.into(), surface, end }
}

/// The hub can acknowledge creation before the new heading arrives in the list.
fn reveal_new_section(app: &mut AppView, layout: super::Layout, heights: Heights) {
    if layout != super::Layout::Sections {
        app.sidebar.reveal = None;
    } else if let Some(id) = &app.sidebar.reveal
        && let Some((_, group)) =
            app.sidebar.groups.iter().find(|(item, _)| matches!(item, drag::Dragged::Section(section) if section == id))
    {
        let scroll = &app.sidebar_scroll;
        let top = -scroll.offset().y;
        let height = scroll.bounds().size.height;
        if group.start < top || group.start + heights.row + LINE_GAP.size() > top + height {
            scroll.set_offset(gpui_kit::point(scroll.offset().x, -group.start));
        }
        app.sidebar.reveal = None;
    }
}

pub(crate) fn shown(app: &AppView, cx: &App) -> Vec<WorkspaceId> {
    grouping::in_order(app, cx, false)
}

/// Including rows in folded groups.
pub(crate) fn listed(app: &AppView, cx: &App) -> Vec<WorkspaceId> {
    grouping::in_order(app, cx, true)
}

pub(crate) fn first_in(app: &AppView, project: &ProjectId, cx: &App) -> Option<WorkspaceId> {
    listed(app, cx).into_iter().find(|id| app.records().workspace(id).is_some_and(|w| &w.project_id == project))
}

/// An archived one is only in Home, and one being made is only a note until it's ready.
pub(crate) fn lists(workspace: &WorkspaceRow) -> bool {
    protocol::model::ArchiveFilter::Hide.lists(workspace.status)
}

pub(super) fn has_line(workspace: &WorkspaceRow) -> bool {
    lists(workspace) || workspace.status == WorkspaceStatus::Creating
}

fn sizes(lines: &[Line], heights: Heights) -> Vec<Pixels> {
    let gaps = lines.iter().skip(1).map(|line| line.gap_before());
    lines.iter().zip(gaps.chain([px(0.0)])).map(|(line, gap)| line.height(heights) + gap).collect()
}

#[cfg(test)]
pub(super) fn places(lines: &[Line], heights: Heights) -> Vec<Pixels> {
    let mut top = px(0.0);
    let mut places = vec![top];
    places.extend(sizes(lines, heights).into_iter().map(|size| {
        top += size;
        top
    }));
    places
}

fn connected(app: &AppView) -> bool {
    matches!(app.linking(), Linking::Ready)
}

fn line(
    app: &AppView,
    Drawn { line, fold, cut, out, .. }: Drawn,
    targets: &Targets,
    line_text: &LineText,
    window: &mut Window,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let element = match line {
        Line::Project(r) => project::row(app, r, Folds { collapsed: fold.collapsed(), out }, window, cx),
        Line::Section(s) => sections::row(app, s, Folds { collapsed: fold.collapsed(), out }, window, cx),
        Line::Automatic(group) => client_ui::sidebar::automatic_heading(group.label(), window, cx).into_any_element(),
        Line::Empty(_) => client_ui::sidebar::empty_project(window, cx).into_any_element(),
        Line::Starting => row::starting(app, line_text, cx),
        Line::Workspace(w) => row::workspace_row(app, &app.records().workspaces()[w], line_text, window, cx),
        Line::Creating(w) => creating(&app.records().workspaces()[w], window, cx),
    };
    let element = match targets.lines.get(&line) {
        Some(&action) => workspace::drop_target(element, action, app, cx),
        None => element,
    };
    match cut {
        None => element,
        Some(_) => div().size_full().overflow_hidden().child(element).into_any_element(),
    }
}

pub(in super::super) fn row_icon(icon: impl IconNamed, color: Hsla, window: &Window) -> Icon {
    Icon::new(icon).sized(look::IconSize::Large, window).text_color(color)
}

fn creating(workspace: &WorkspaceRow, window: &Window, cx: &mut Context<AppView>) -> AnyElement {
    div()
        .id(ElementId::Name(format!("creating-{}", workspace.id).into()))
        .pl(title_inset(window))
        .h(ROW_SIZE.height(window))
        .flex()
        .items_center()
        .typeset(look::Type::Body, window)
        .text_color(look::colors(cx).text_muted)
        .child("Creating a workspace…")
        .test_support()
        .into_any_element()
}

pub(crate) fn render(
    app: &AppView,
    arranged: Arranged,
    window: &Window,
    cx: &mut Context<AppView>,
) -> impl IntoElement {
    let colors = look::colors(cx);
    let background = colors.sidebar;
    // A moving mark builds this view again on every frame, so only the lines on screen are built, and a long list
    // costs no more than a short one.
    let Arranged { lines, surface, end, targets } = arranged;
    let heights = Heights::of(window);
    let place = |(index, drawn): (usize, &Drawn)| reorder::Drawn {
        top: drawn.top,
        height: drawn.cut.unwrap_or_else(|| drawn.line.height(heights)),
        above: app.sidebar.dragging.as_ref().is_some_and(|drag| drag.rows.contains(&index)),
    };
    // The surface first, so it's drawn under the lines it's for.
    let first_line = usize::from(surface.is_some());
    let places: Rc<[reorder::Drawn]> =
        surface.iter().map(drag::surface_drawn).chain(lines.iter().enumerate().map(place)).collect();
    let indicators = unread::indicators(cx.entity(), lines.clone());
    let heading = (connected(app) || !app.records().projects().is_empty()).then(|| {
        let content = if targets.first_pin {
            // Use the toolbar's height so the first section stays under the pointer.
            let pin = client_ui::sidebar::automatic_heading(Group::Pinned.label(), window, cx).into_any_element();
            workspace::drop_target(pin, Action::Pin(true), app, cx)
        } else {
            heading::heading(app, connected(app), window, cx)
        };
        div().flex_none().px(LIST_PAD).pt(LIST_PAD).child(content)
    });
    let rows = reorder::rows(cx.entity(), places, end, move |app, in_sight, window, cx| {
        let line_text = LineText::new(window, cx);
        let drawn = |&ix: &usize| match ix.checked_sub(first_line) {
            Some(at) => line(app, lines[at], &targets, &line_text, window, cx),
            None => drag::surface(cx),
        };
        in_sight.iter().map(drawn).collect()
    });
    let list = div().id("workspaces").overflow_y_scroll().track_scroll(&app.sidebar_scroll).child(rows);
    v_flex()
        .size_full()
        .bg(background)
        .line_right(cx)
        .child(nav::nav(app, window, cx))
        .children(heading)
        .child(
            reorder::hears_the_pointer(
                div().id("workspaces-list").flex_1().min_h_0().flex().flex_col(),
                |t| &mut t.sidebar.hold,
                cx,
            )
            // A drag is told to every element that listens for it, wherever the pointer is, so a project dragged
            // past either end of the list still goes there.
            .on_drag_move(cx.listener(AppView::drag_over::<drag::Dragged>))
            .on_drag_move(cx.listener(AppView::drag_over::<workspace::Drag>))
            .child(list.flex_1().min_h_0().px(LIST_PAD).pt(LINE_GAP))
            .test_support(),
        )
        .child(footer::footer(app, window, cx))
        .child(indicators)
}

#[cfg(test)]
mod tests {
    use gpui_kit::px;

    use super::{Heights, Line, sizes};

    #[test]
    fn each_line_takes_its_height_and_the_gap_below_it() {
        let lines = [
            Line::Project(0),
            Line::Workspace(0),
            Line::Workspace(1),
            Line::Creating(2),
            Line::Project(1),
            Line::Project(2),
            Line::Workspace(3),
        ];

        assert_eq!(
            sizes(&lines, Heights::IN_TESTS),
            [px(40.0), px(40.0), px(40.0), px(44.0), px(44.0), px(40.0), px(36.0)]
        );
    }
}
