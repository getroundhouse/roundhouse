use std::ops::Range;
use std::rc::Rc;
use std::time::Instant;

use client_core::workspace_order::Sort;
use fold::{Drawn, Fold, Laid};
use gpui_kit::component::{Icon, IconNamed, v_flex};
use gpui_kit::{
    AnyElement, App, Context, ElementId, Hsla, InteractiveElement as _, IntoElement, ParentElement, Pixels, Styled,
    TestSupportExt as _, Window, div, px,
};
use look::{IconSizing as _, LineText, Lined as _, RowSize, Typeset as _};
use protocol::model::{ProjectId, Workspace, WorkspaceId, WorkspaceStatus};

use super::{drag, fold, footer, heading, nav, project, row, unread};
use crate::app::{AppView, Linking, TOP_STRIP};
use crate::reorder;
use crate::settings::Settings;

pub(crate) const SORTS: [Sort; 2] = [Sort::LastActive, Sort::Oldest];

/// Every place's row in the sidebar. The list places each line by its size, so what's drawn takes it from here too.
pub(super) const ROW_SIZE: RowSize = RowSize::Regular;
pub(super) const HEADING_SIZE: RowSize = RowSize::Small;
pub(super) const ROW_PAD: look::Space = look::Space::Small;
pub(super) const MARK_INDENT: look::Space = look::Space::Small;
pub(super) const MARK_GAP: look::Space = look::Space::Small;
const LINE_GAP: look::Space = look::Space::XSmall;
pub(super) const GROUP_GAP: look::Space = look::Space::Small;
pub(super) const LIST_PAD: look::Space = look::Space::Small;

/// A line of the sidebar's list, by where its record is in the app's lists, which can't change between the frame making
/// the lines and drawing them.
#[derive(Clone, Copy)]
pub(super) enum Line {
    Heading,
    Project(usize),
    Workspace(usize),
    Creating(usize),
}

/// A workspace being made and the one made are one line, so its row takes the note's place.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(super) enum LineId {
    Heading,
    Project(ProjectId),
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
            Line::Heading => heights.heading,
            Line::Project(_) | Line::Workspace(_) | Line::Creating(_) => heights.row,
        }
    }

    pub(super) fn is_workspace(self) -> bool {
        matches!(self, Line::Workspace(_) | Line::Creating(_))
    }

    pub(super) fn id(self, app: &AppView) -> LineId {
        match self {
            Line::Heading => LineId::Heading,
            Line::Project(r) => LineId::Project(app.records().projects()[r].id.clone()),
            Line::Workspace(w) | Line::Creating(w) => LineId::Workspace(app.records().workspaces()[w].id.clone()),
        }
    }

    pub(super) fn project(self, app: &AppView) -> Option<&ProjectId> {
        match self {
            Line::Heading => None,
            Line::Project(r) => Some(&app.records().projects()[r].id),
            Line::Workspace(w) | Line::Creating(w) => Some(&app.records().workspaces()[w].project_id),
        }
    }

    pub(super) fn gap_before(self, next: Line) -> Pixels {
        match (self, next) {
            (Line::Heading, _) | (_, Line::Workspace(_) | Line::Creating(_)) => LINE_GAP.size(),
            (_, Line::Project(_) | Line::Heading) => GROUP_GAP.size(),
        }
    }
}

/// While the list is in use, at `now`, workspaces keep their order, as [`Hold::held`](crate::reorder::Hold::held) says.
fn lines(app: &AppView, settings: &Settings, now: Instant, shows: impl Fn(&ProjectId) -> bool) -> Vec<Line> {
    let sort = settings.sidebar_sort;
    let projects = app.records().projects();
    let heading = connected(app) || !projects.is_empty();
    let mut lines = if heading { vec![Line::Heading] } else { Vec::new() };
    let held = app.sidebar.hold.held(&sort, now);
    let workspaces = app.records().workspaces();
    let line = |w: usize| if lists(&workspaces[w]) { Line::Workspace(w) } else { Line::Creating(w) };
    for r in drag::ordered(projects, app.sidebar.project_order(settings)) {
        let project = &projects[r];
        lines.push(Line::Project(r));
        if !shows(&project.id) {
            continue;
        }
        let mut listed: Vec<usize> = (0..workspaces.len())
            .filter(|&w| workspaces[w].project_id == project.id && has_line(&workspaces[w]))
            .collect();
        sort.sort(&mut listed, workspaces);
        if let Some(held) = held {
            crate::reorder::keep_held(&mut listed, workspaces, held);
        }
        lines.extend(listed.into_iter().map(line));
    }
    lines
}

pub(crate) struct Arranged {
    pub(super) lines: Rc<[Drawn]>,
    pub(super) surface: Option<Range<Pixels>>,
    pub(super) end: Pixels,
}

/// Done on every frame, even while the sidebar is hidden, so a line that moved meanwhile is in place once it shows.
pub(crate) fn arrange(app: &mut AppView, window: &mut Window, cx: &mut App) -> Arranged {
    app.keep_up_with_a_drag(window, cx);
    let settings = crate::settings::get(cx);
    let (sort, collapsed) = (settings.sidebar_sort, &settings.collapsed_projects);
    let fold = |project: &ProjectId| Fold::of(collapsed.contains(project), app.sidebar.folding.contains(project));
    let lines = lines(app, &settings, cx.background_executor().now(), |project| fold(project).has_lines());
    let folds = fold::folds(&lines, |project| fold(&app.records().projects()[project].id));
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
    app.sidebar.groups =
        drag::groups(&resting, &sent.places, |project| app.records().projects()[project].id.clone(), heights);
    let Laid { lines: mut drawn, end, settled } = fold::lay(&lines, &folds, &sent, heights);
    let dragged = drawn.iter().position(|drawn| matches!(drawn.line, Line::Project(_)) && lifted(app, drawn.line));
    let surface = app.sidebar.carry(&mut drawn, dragged, heights);
    // Only the projects listed, so one that goes partway isn't kept.
    let still_folding = |drawn: &Drawn| match drawn.line {
        Line::Project(project) if drawn.fold.moving() && !settled.contains(&project) => {
            Some(app.records().projects()[project].id.clone())
        }
        _ => None,
    };
    app.sidebar.folding = drawn.iter().filter_map(still_folding).collect();
    app.sidebar.hold.showed(sort, shown);
    Arranged { lines: drawn.into(), surface, end }
}

pub(crate) fn shown(app: &AppView, cx: &App) -> Vec<WorkspaceId> {
    let collapsed = crate::settings::get(cx).collapsed_projects;
    in_order(app, cx, |project| !collapsed.contains(project))
}

/// Including a collapsed project's.
pub(crate) fn listed(app: &AppView, cx: &App) -> Vec<WorkspaceId> {
    in_order(app, cx, |_| true)
}

pub(crate) fn first_in(app: &AppView, project: &ProjectId, cx: &App) -> Option<WorkspaceId> {
    in_order(app, cx, |id| id == project).into_iter().next()
}

fn in_order(app: &AppView, cx: &App, shows: impl Fn(&ProjectId) -> bool) -> Vec<WorkspaceId> {
    let workspaces = app.records().workspaces();
    let workspace = |line: Line| if let Line::Workspace(w) = line { Some(workspaces[w].id.clone()) } else { None };
    let lines = lines(app, &crate::settings::get(cx), cx.background_executor().now(), shows);
    lines.into_iter().filter_map(workspace).collect()
}

/// An archived one is only in Home, and one being made is only a note until it's ready.
pub(crate) fn lists(workspace: &Workspace) -> bool {
    matches!(workspace.status, WorkspaceStatus::Ready | WorkspaceStatus::Archiving)
}

pub(super) fn has_line(workspace: &Workspace) -> bool {
    lists(workspace) || workspace.status == WorkspaceStatus::Creating
}

fn sizes(lines: &[Line], heights: Heights) -> Vec<Pixels> {
    let gaps = lines.windows(2).map(|pair| pair[0].gap_before(pair[1]));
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

fn lifted(app: &AppView, line: Line) -> bool {
    app.sidebar.dragging.as_ref().is_some_and(|dragging| line.project(app) == Some(&dragging.project))
}

fn line(
    app: &AppView,
    Drawn { line, fold, cut, out, .. }: Drawn,
    line_text: &LineText,
    window: &mut Window,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let element = match line {
        Line::Heading => heading::heading(app, connected(app), window, cx),
        Line::Project(r) => project::row(app, &app.records().projects()[r], fold.collapsed(), out, window, cx),
        Line::Workspace(w) => row::workspace_row(app, &app.records().workspaces()[w], line_text, window, cx),
        Line::Creating(w) => creating(&app.records().workspaces()[w], window, cx),
    };
    match cut {
        None => element,
        Some(_) => div().size_full().overflow_hidden().child(element).into_any_element(),
    }
}

pub(in super::super) fn row_icon(icon: impl IconNamed, color: Hsla, window: &Window) -> Icon {
    Icon::new(icon).sized(look::IconSize::Large, window).text_color(color)
}

fn row_inset() -> Pixels {
    ROW_PAD.size() + MARK_INDENT.size()
}

fn creating(workspace: &Workspace, window: &Window, cx: &mut Context<AppView>) -> AnyElement {
    div()
        .id(ElementId::Name(format!("creating-{}", workspace.id).into()))
        .pl(row_inset() + look::Size::Row.width(window) + MARK_GAP.size())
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
    let Arranged { lines, surface, end } = arranged;
    let heights = Heights::of(window);
    let place = |drawn: &Drawn| reorder::Drawn {
        top: drawn.top,
        height: drawn.cut.unwrap_or_else(|| drawn.line.height(heights)),
        above: lifted(app, drawn.line),
    };
    // The surface first, so it's drawn under the lines it's for.
    let first_line = usize::from(surface.is_some());
    let places: Rc<[reorder::Drawn]> = surface.iter().map(drag::surface_drawn).chain(lines.iter().map(place)).collect();
    let indicators = unread::indicators(cx.entity(), lines.clone());
    let list =
        reorder::list(cx.entity(), "workspaces", &app.sidebar_scroll, places, end, move |app, in_sight, window, cx| {
            let line_text = LineText::new(window, cx);
            let drawn = |&ix: &usize| match ix.checked_sub(first_line) {
                Some(at) => line(app, lines[at], &line_text, window, cx),
                None => drag::surface(cx),
            };
            in_sight.iter().map(drawn).collect()
        });
    v_flex()
        .size_full()
        .bg(background)
        .line_right(cx)
        // It stays put, so the list scrolls under its bottom edge rather than under the window's buttons.
        .child(div().flex_none().h(TOP_STRIP.height(window)))
        .child(nav::nav(app, window, cx))
        .child(
            reorder::hears_the_pointer(
                div().id("workspaces-list").flex_1().min_h_0().flex().flex_col(),
                |t| &mut t.sidebar.hold,
                cx,
            )
            // A drag is told to every element that listens for it, wherever the pointer is, so a project dragged
            // past either end of the list still goes there.
            .on_drag_move(cx.listener(AppView::drag_project))
            .child(list.flex_1().min_h_0().px(LIST_PAD).pt(LIST_PAD))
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
            Line::Heading,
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
            [px(32.0), px(40.0), px(40.0), px(40.0), px(44.0), px(44.0), px(40.0), px(36.0)]
        );
    }
}
