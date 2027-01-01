use std::rc::Rc;
use std::sync::Arc;

use client_core::workspace_order::Sort;
use client_ui::sidebar::lines;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, ElementId, Entity, InteractiveElement as _, IntoElement, ParentElement,
    Pixels, ScrollHandle, StatefulInteractiveElement as _, Styled, Subscription, Window, div, px,
};
use look::{InRegion as _, LineText, Placed, Region, RowSize};
use protocol::client::chat_lists::WorkspaceRow;
use protocol::model::{ProjectId, WorkspaceId, WorkspaceStatus};

use super::bar;
use crate::app::AppView;
use crate::reorder;
use crate::reorder::{Arrangement, Drawn, Hold, Places};
use crate::sidebar::{Standing, doing, row_menu, standing};

/// As a table's rows are. The list places each row by its size, so what's drawn there takes it from here too.
const ROW_SIZE: RowSize = RowSize::Large;
/// Wide enough for most names.
const PROJECT_WIDTH: Pixels = px(160.0);

pub(crate) struct Home {
    pub(crate) search: Entity<InputState>,
    /// `None` for all projects.
    pub(crate) project: Option<ProjectId>,
    pub(crate) archived: ArchiveFilter,
    pub(crate) sort: Sort,
    /// The list is made again each frame, so it can't keep that itself.
    pub(super) scroll: ScrollHandle,
    pub(super) places: Places<WorkspaceId>,
    /// Holds the list's order, for as long as it shows the same workspaces in the same order.
    pub(super) hold: Hold<Showing>,
    pub(super) _following: Subscription,
}

/// Changing any of it lists them again at once, even while the order holds.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct Showing {
    pub(super) project: Option<ProjectId>,
    pub(super) archived: ArchiveFilter,
    pub(super) sort: Sort,
    pub(super) search: String,
}

impl Home {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<AppView>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let following = cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        Self {
            search,
            project: None,
            archived: ArchiveFilter::Show,
            sort: Sort::LastActive,
            scroll: ScrollHandle::new(),
            places: Places::default(),
            hold: Hold::default(),
            _following: following,
        }
    }

    /// Called while Home isn't drawn, so it hears nothing of the pointer, and the rows are in their places at once
    /// when it's drawn again.
    pub(crate) fn not_drawn(&mut self) {
        self.hold.not_drawn();
        self.places.forget();
    }
}

pub(crate) use protocol::model::ArchiveFilter;

pub(crate) fn archive_label(filter: ArchiveFilter) -> &'static str {
    match filter {
        ArchiveFilter::Hide => "Hiding archived",
        ArchiveFilter::Show => "Showing all",
        ArchiveFilter::Only => "Only archived",
    }
}

pub(crate) const SORTS: [Sort; 3] = [Sort::LastActive, Sort::Newest, Sort::Name];

/// The search matches the name or the branch, in any case.
pub(super) fn listed(
    workspaces: &[Arc<WorkspaceRow>],
    project: Option<&ProjectId>,
    archived: ArchiveFilter,
    sort: Sort,
    search: &str,
) -> Vec<usize> {
    let search = search.trim().to_lowercase();
    let matches = |w: &WorkspaceRow| {
        search.is_empty()
            || w.label().to_lowercase().contains(&search)
            || w.branch.as_str().to_lowercase().contains(&search)
    };
    let mut listed: Vec<usize> = (0..workspaces.len())
        .filter(|&i| {
            let w = &workspaces[i];
            project.is_none_or(|project| &w.project_id == project) && archived.lists(w.status) && matches(w)
        })
        .collect();
    sort.sort(&mut listed, workspaces);
    listed
}

pub(crate) struct Rows {
    pub(super) listed: Rc<[usize]>,
    pub(super) drawn: Rc<[Drawn]>,
    pub(super) end: Pixels,
}

/// While someone is using the list, the workspaces stay in the order they were in, and any that come meanwhile go
/// after them. The rows a search keeps go straight to their places as it's typed.
pub(crate) fn arrange(app: &mut AppView, window: &mut Window, cx: &App) -> Rows {
    let home = &app.home;
    let showing = Showing {
        project: app.home_project().cloned(),
        archived: home.archived,
        sort: home.sort,
        search: home.search.read(cx).value().to_string(),
    };
    let workspaces = app.records().workspaces();
    let mut listed = listed(workspaces, showing.project.as_ref(), home.archived, home.sort, &showing.search);
    if let Some(held) = home.hold.held(&showing, cx.background_executor().now()) {
        reorder::keep_held(&mut listed, workspaces, held);
    }
    let ids: Vec<WorkspaceId> = listed.iter().map(|&w| workspaces[w].id.clone()).collect();
    if home.hold.last_showing().is_some_and(|shown| shown.search != showing.search) {
        app.home.places.forget();
    }
    let height = ROW_SIZE.height(window);
    let Arrangement { drawn, end, .. } = app.home.places.arrange(ids.iter().map(|id| (id.clone(), height)), window, cx);
    app.home.hold.showed(showing, ids);
    let drawn = drawn.iter().map(|&top| Drawn { top, height, above: false }).collect();
    Rows { listed: listed.into(), drawn, end }
}

pub(crate) fn page(app: &AppView, rows: Rows, window: &Window, cx: &mut Context<AppView>) -> impl IntoElement {
    let Rows { listed, drawn, end } = rows;
    let empty = listed.is_empty();
    // A moving mark builds this view again on every frame, so only the rows on screen are built.
    let rows = reorder::rows(cx.entity(), drawn, end, move |app, in_sight, window, cx| {
        let line_text = LineText::new(window, cx);
        let build = |&ix: &usize| row(app, &app.records().workspaces()[listed[ix]], &line_text, cx);
        in_sight.iter().map(build).collect()
    });
    let list = div().id("home-rows").overflow_y_scroll().track_scroll(&app.home.scroll).child(rows);
    let list = reorder::hears_the_pointer(
        div().id("home-list").flex_1().min_h_0().flex().flex_col(),
        |t| &mut t.home.hold,
        cx,
    )
    .child(list.flex_1().min_h_0());
    v_flex()
        .region(Region::Home)
        .size_full()
        .child(bar::bar(app, window, cx))
        .when(empty, |d| d.child(nothing_listed()))
        .when(!empty, |d| d.child(list))
}

fn row(app: &AppView, workspace: &WorkspaceRow, line_text: &LineText, cx: &mut Context<AppView>) -> AnyElement {
    let muted = look::colors(cx).text_muted;
    let Standing { signal, work, needs_a_look } = standing(app, workspace, cx);
    let project = app.project(&workspace.project_id).map_or_default(|r| r.name.clone());
    let expiring = app
        .expiring_in_ms(&workspace.id, look::now_ms(cx))
        .map(|left_ms| line_text.detail.set(div().flex_none().text_color(muted).child(look::expires_in(left_ms))));
    let drawn = client_core::workspace_lines::drawn(workspace.status, app.records().workspace_lines(&workspace.id));
    let lines = drawn
        .map(|drawn| lines(ElementId::Name(format!("home-lines-{}", workspace.id).into()), drawn, &line_text.code));
    let target = client_ui::Destination::Workspace(workspace.id.clone());
    let row = look::list_row(ElementId::Name(format!("home-{}", workspace.id).into()), ROW_SIZE)
        .on_click(cx.listener(move |t, _, window, cx| t.go_to(target.clone(), window, cx)))
        .child(look::mark(signal, work, look::Size::Inline, cx))
        .child(
            line_text
                .body
                .set(div().flex_1().min_w_0().truncate())
                .when(needs_a_look, look::Typeset::emphasis)
                .when(!needs_a_look, |d| d.text_color(muted))
                .child(workspace.label().to_string()),
        )
        .children(expiring)
        .children(lines)
        .child(line_text.detail.set(div().flex_none().w(PROJECT_WIDTH).truncate().text_color(muted).child(project)))
        .child(row_button(app, workspace, &line_text.detail, cx));
    let row = if workspace.status == WorkspaceStatus::Archived {
        row.right_click_menu(archived_menu(app, &workspace.id, cx))
    } else {
        row.right_click_menu(row_menu(app, workspace, |t| &mut t.home.hold, cx))
    };
    // In from the pane's edges, as a list's rows are, since the list places each row itself.
    div().w_full().px(look::ROWS_INSET).child(row).into_any_element()
}

fn archived_menu(
    app: &AppView,
    id: &WorkspaceId,
    cx: &Context<AppView>,
) -> impl Fn(look::Menu, &mut Window, &mut App) -> look::Menu + 'static {
    let (this, off) = (cx.weak_entity(), !app.is_free(cx));
    let (id, restored) = (id.clone(), id.clone());
    let restore: client_ui::Choose = Rc::new(move |_, cx| {
        let _ = this.update(cx, |t, cx| t.restore(restored.clone(), cx));
    });
    move |menu, _, _| client_ui::archived_workspace_rows(menu, &id, &restore, off)
}

fn row_button(app: &AppView, workspace: &WorkspaceRow, small: &Placed, cx: &mut Context<AppView>) -> AnyElement {
    if let Some(waiting) = client_core::moving::doing(workspace.status) {
        return doing(format!("home-doing-{}", workspace.id), waiting, small, cx).into_any_element();
    }
    let archived = workspace.status == WorkspaceStatus::Archived;
    let (icon, what) = if archived { (Lucide::ArchiveRestore, "Restore") } else { (Lucide::Archive, "Archive") };
    let id = workspace.id.clone();
    look::icon_button(
        ElementId::Name(format!("home-{}-{}", what.to_lowercase(), workspace.id).into()),
        look::ButtonKind::Quiet,
        look::ControlSize::Small,
        icon,
    )
    .tooltip(what)
    .off(!app.is_free(cx))
    .on_click(cx.listener(move |t, _, _, cx| {
        // The row under it would take the click too, and show the workspace.
        cx.stop_propagation();
        if archived {
            t.restore(id.clone(), cx);
        } else {
            t.archive(id.clone(), false, cx);
        }
    }))
    .into_any_element()
}

fn nothing_listed() -> impl IntoElement {
    look::nothing_to_show("No workspaces to show").id("home-nothing")
}
