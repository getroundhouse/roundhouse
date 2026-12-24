use client_ui::sidebar::{self, ProjectPicker};
use gpui_kit::base::Popover;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Anchor, AnyElement, App, ClickEvent, Context, Entity, Focusable as _, Window};
use look::{Menu, Space, menu_row};

use super::grouping::Order;
use super::{Layout, SORTS, drag, sections};
use crate::app::AppView;

pub(super) fn heading(app: &AppView, connected: bool, window: &Window, cx: &mut Context<AppView>) -> AnyElement {
    let this = cx.weak_entity();
    let arrange = sidebar::sliders().menu(Anchor::TopLeft, move |menu, _, cx| {
        let Some(view) = this.upgrade() else { return menu };
        choices(menu, &view, cx)
    });
    let filter = app.sidebar_filter(cx).and_then(|id| {
        let project = app.records().project(&id)?;
        Some(sidebar::clear_filter(&project.name).on_click(cx.listener(|app, event: &ClickEvent, window, cx| {
            if event.is_keyboard() {
                window.focus_prev(cx);
            }
            app.change_sidebar(cx, |sidebar| sidebar.filter = None);
        })))
    });
    let picker = picker(filter.is_some(), cx);
    let this = cx.weak_entity();
    let add = sidebar::add_menu().off(!connected).menu(Anchor::TopRight, move |menu, _, cx| {
        let Some(view) = this.upgrade() else { return menu };
        let sidebar = &view.read(cx).sidebar;
        let project = this.clone();
        let section = this.clone();
        let menu = menu.row(sidebar::project_action().on_choose(move |window, cx| {
            let _ = project.update(cx, |app, cx| app.add_repository(window, cx));
        }));
        menu.when(!sidebar.without_sections, |menu| {
            menu.row(sidebar::section_action().off(!sidebar.editable).on_choose(move |window, cx| {
                sections::add(&section, window, cx);
            }))
        })
    });
    sidebar::toolbar(arrange, picker, filter, add, window)
}

fn picker(filtered: bool, cx: &Context<AppView>) -> Popover {
    let app = cx.weak_entity();
    Popover::new("sidebar-projects")
        .anchor(Anchor::TopLeft)
        .offset(Space::XSmall.size())
        .trigger(sidebar::filter_projects().on(filtered))
        .content(move |_, window, cx| {
            let popover = cx.weak_entity();
            let target = app.clone();
            window.use_state(cx, move |window, cx| {
                let view = app.upgrade();
                let app = view.as_ref().map(|view| view.read(cx));
                let projects = app.map_or(&[][..], |app| app.records().projects());
                let order =
                    app.map_or_default(|app| drag::ordered(projects, &app.sidebar_preferences(cx).project_order));
                let choices =
                    order.into_iter().map(|i| (projects[i].id.clone(), projects[i].name.clone())).collect::<Vec<_>>();
                let selected = app.and_then(|app| app.sidebar_filter(cx));
                let picker = ProjectPicker::new(choices, selected, window, cx, move |id, window, cx| {
                    let _ = popover.update(cx, |state, cx| state.dismiss(window, cx));
                    let _ = target.update(cx, |app, cx| app.change_sidebar(cx, |sidebar| sidebar.filter = id));
                });
                picker.focus_handle(cx).focus(window, cx);
                picker
            })
        })
}

fn choices(menu: Menu, view: &Entity<AppView>, cx: &App) -> Menu {
    let app = view.read(cx);
    let Order { layout: current, sort: sort_by, .. } = Order::new(app, app.sidebar_preferences(cx));
    let layouts = [Layout::Project, Layout::Status, Layout::Sections, Layout::Recent]
        .into_iter()
        .filter(|layout| !app.sidebar.without_sections || *layout != Layout::Sections)
        .map(|layout| {
            let target = view.downgrade();
            menu_row(layout.label()).chosen(layout == current).on_choose(move |_, cx| {
                let _ = target.update(cx, |app, cx| app.change_sidebar(cx, |sidebar| sidebar.layout = layout));
            })
        });
    let sorts = SORTS.into_iter().filter(|_| current != Layout::Recent).map(|sort| {
        let target = view.downgrade();
        menu_row(sort.label()).chosen(sort == sort_by).on_choose(move |_, cx| {
            let _ = target.update(cx, |app, cx| app.change_sidebar(cx, |sidebar| sidebar.sort = sort));
        })
    });
    sidebar::group_and_sort(menu, layouts, sorts)
}
