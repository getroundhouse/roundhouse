use client_core::workspace_order::Sort;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Div, IntoElement, ParentElement, RenderOnce, Styled, Window, div, px,
};
use look::{ControlSize, Menu, Space, Type, Typeset as _, menu_row};
use protocol::model::ProjectId;

use super::ProjectPicker;
use super::rows::Group::{Automatic, Folded, Project, Section};
use super::rows::ProjectName::{Heading, OnDemand};
use super::rows::Task::{Fares, Map, Refunds, Routes, Tickets};
use super::rows::{Group, group};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SidebarView {
    EmptyProject,
    Projects,
    Status,
    Recent,
    Filtered,
    Pinned,
    Sections(SectionView),
    Arrange,
    ArrangeRecent,
    LongFilter,
    Filter(&'static str),
    Adding,
    FilteredSections,
    Shortcuts(Shortcut),
    Plus(PlusView),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SectionView {
    Open,
    Moved,
    OneIcon,
    Collapsed,
    EmptySection,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PlusView {
    AtRest,
    OverWorkspace,
    OverSection,
    NarrowSection,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Shortcut {
    Rest,
    Heading,
    Button,
}

#[derive(IntoElement)]
pub struct WorkspaceSidebar {
    view: SidebarView,
    navigation: Vec<AnyElement>,
}

pub fn workspace_sidebar(view: SidebarView) -> WorkspaceSidebar {
    WorkspaceSidebar { view, navigation: Vec::new() }
}

impl ParentElement for WorkspaceSidebar {
    fn extend(&mut self, children: impl IntoIterator<Item = AnyElement>) {
        self.navigation.extend(children);
    }
}

impl RenderOnce for WorkspaceSidebar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { view, navigation } = self;
        let mut sidebar = v_flex()
            .w_full()
            .bg(look::colors(cx).sidebar)
            .text_color(look::colors(cx).text)
            .typeset(Type::Body, window);
        if !navigation.is_empty() {
            // Keep the app’s navigation through Search and clip the scene caption.
            sidebar = sidebar.child(div().h(px(213.0)).overflow_hidden().children(navigation));
        }
        let list = v_flex().p(Space::Small).gap(Space::XSmall).child(heading(view, window));
        let rows = groups(v_flex().gap(Space::Small), view, window, cx);
        let menu = match view {
            SidebarView::Arrange | SidebarView::ArrangeRecent => {
                look::shown_menu(window, cx, move |menu, _, _| choices(menu, view)).into_any_element()
            }
            SidebarView::Adding => look::shown_menu(window, cx, |menu, _, _| {
                menu.row(super::project_action()).row(super::section_action())
            })
            .into_any_element(),
            SidebarView::Filter(query) => {
                let projects = ["atlas", "atlas-docs", "guide", "signs", "timetables"]
                    .map(|name| (ProjectId::from(name), name.to_owned()));
                let picker = cx.new(|cx| ProjectPicker::new(projects, None, window, cx, |_, _, _| {}));
                picker.update(cx, |picker, cx| picker.set_query(query, window, cx));
                picker.into_any_element()
            }
            SidebarView::Projects
            | SidebarView::Status
            | SidebarView::Recent
            | SidebarView::Filtered
            | SidebarView::Pinned
            | SidebarView::Sections(_)
            | SidebarView::Shortcuts(_)
            | SidebarView::Plus(_)
            | SidebarView::EmptyProject
            | SidebarView::LongFilter
            | SidebarView::FilteredSections => return sidebar.child(list.child(rows)),
        };
        let anchor = h_flex()
            .col_start(1)
            .row_start(1)
            .items_start()
            .when(view == SidebarView::Adding, Styled::justify_end)
            .when(matches!(view, SidebarView::Filter(_)), |d| {
                d.pl(ControlSize::Small.height(window) + Space::XSmall.size())
            });
        // Leave room for whichever is taller, the menu or the list it covers.
        let open =
            div().grid().grid_cols(1).grid_rows(1).child(rows.col_start(1).row_start(1)).child(anchor.child(menu));
        sidebar.child(list.child(open))
    }
}

fn heading(view: SidebarView, window: &Window) -> AnyElement {
    let arrange = super::sliders().on(matches!(view, SidebarView::Arrange | SidebarView::ArrangeRecent));
    let filtered = matches!(view, SidebarView::Filtered | SidebarView::FilteredSections | SidebarView::LongFilter);
    let funnel = super::filter_projects().on(filtered || matches!(view, SidebarView::Filter(_)));
    let filter = filtered
        .then(|| super::clear_filter(if view == SidebarView::LongFilter { "regional-transit-guide" } else { "atlas" }));
    super::toolbar(arrange, funnel, filter, super::add_menu().on(view == SidebarView::Adding), window)
}

fn choices(menu: Menu, view: SidebarView) -> Menu {
    let recent = view == SidebarView::ArrangeRecent;
    let selected = if recent { "Activity date" } else { "My sections" };
    let layouts = ["Project", "Status", "My sections", "Activity date"];
    let sorts = [Sort::LastActive, Sort::Oldest].into_iter().filter(|_| !recent);
    super::group_and_sort(
        menu,
        layouts.map(|name| menu_row(name).chosen(name == selected)),
        sorts.map(|sort| menu_row(sort.label()).chosen(sort == Sort::LastActive)),
    )
}

fn groups(list: Div, view: SidebarView, window: &Window, cx: &App) -> Div {
    let block = |kind, title, tasks: &[_], project| group(kind, title, tasks, project, window, cx);
    match view {
        SidebarView::Projects | SidebarView::Pinned => {
            let pinned = view == SidebarView::Pinned;
            let guide = if pinned { &[Refunds][..] } else { &[Map, Refunds][..] };
            list.when(pinned, |l| l.child(block(Automatic, "Pinned", &[Map], OnDemand)))
                .child(block(Project, "atlas", &[Routes, Fares, Tickets], Heading))
                .child(block(Project, "guide", guide, Heading))
        }
        SidebarView::Arrange | SidebarView::Filter(_) | SidebarView::Adding => {
            sections(list, SectionView::OneIcon, window, cx)
        }
        SidebarView::LongFilter => list.child(block(Automatic, "Today", &[Map], Heading)),
        SidebarView::FilteredSections => list
            .child(block(Section(Some(Lucide::Route)), "New routes", &[Routes], Heading))
            .child(block(Section(None), "Fare changes", &[Fares], Heading))
            .child(block(Automatic, "Unsorted", &[Tickets], Heading)),
        SidebarView::Shortcuts(state) => {
            let icon = Some(Lucide::Route);
            let routes = match state {
                Shortcut::Rest => Section(icon),
                Shortcut::Heading => Group::Pointed(icon),
                Shortcut::Button => Group::ExpandedSection(icon, 289),
            };
            list.child(block(routes, "New routes", &[Routes], OnDemand)).child(block(
                Section(None),
                "Fare changes",
                &[Fares],
                OnDemand,
            ))
        }
        SidebarView::Plus(state) => plus_rows(list, state, window, cx),
        SidebarView::EmptyProject => list
            .child(block(Project, "atlas", &[], Heading).child(super::empty_project(window, cx)))
            .child(block(Project, "guide", &[Map], Heading)),
        SidebarView::Recent | SidebarView::ArrangeRecent => {
            let today = block(Automatic, "Today", &[Routes, Map, Fares], OnDemand);
            let yesterday = block(Automatic, "Yesterday", &[Tickets, Refunds], OnDemand);
            list.child(today).child(yesterday)
        }
        SidebarView::Filtered | SidebarView::Status => by_status(list, view, window, cx),
        SidebarView::Sections(state) => sections(list, state, window, cx),
    }
}

fn plus_rows(list: Div, state: PlusView, window: &Window, cx: &App) -> Div {
    let kind = match state {
        PlusView::AtRest => Project,
        PlusView::OverWorkspace => Group::ExpandedProject,
        PlusView::OverSection | PlusView::NarrowSection => {
            let width = if state == PlusView::NarrowSection { 220 } else { 289 };
            return list.child(group(
                Group::ExpandedSection(Some(Lucide::Route), width),
                "New routes",
                &[Routes, Map],
                OnDemand,
                window,
                cx,
            ));
        }
    };
    list.child(group(kind, "atlas", &[Routes], Heading, window, cx))
}

fn by_status(list: Div, view: SidebarView, window: &Window, cx: &App) -> Div {
    let filtered = view == SidebarView::Filtered;
    let project = if filtered { Heading } else { OnDemand };
    let block = |title, tasks: &[_]| group(Automatic, title, tasks, project, window, cx);
    list.child(block("Needs you", &[Fares]))
        .child(block("Working", if filtered { &[Routes] } else { &[Routes, Refunds] }))
        .child(block("Idle", if filtered { &[Tickets] } else { &[Map, Tickets] }))
}

fn sections(list: Div, view: SectionView, window: &Window, cx: &App) -> Div {
    let block = |kind, title, tasks: &[_]| group(kind, title, tasks, OnDemand, window, cx);
    let routes = Section(Some(Lucide::Route));
    let fares_icon = (view != SectionView::OneIcon).then_some(Lucide::ListChecks);
    let fares = Section(fares_icon);
    let list =
        list.child(block(routes, "New routes", if view == SectionView::Moved { &[Routes] } else { &[Routes, Map] }));
    let list = match view {
        SectionView::Collapsed => list.child(block(Folded(fares_icon), "Fare changes", &[])),
        SectionView::Moved => list.child(block(fares, "Fare changes", &[Map, Fares, Refunds])),
        SectionView::EmptySection => list.child(block(fares, "Fare changes", &[])),
        SectionView::Open | SectionView::OneIcon => list.child(block(fares, "Fare changes", &[Fares, Refunds])),
    };
    list.child(block(Automatic, "Unsorted", &[Tickets]))
}
