use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, IconName, h_flex};
use gpui_kit::{Context, InteractiveElement as _, IntoElement, ParentElement, Styled, WeakEntity, Window, div};

use super::{ArchiveFilter, SORTS};
use crate::app::AppView;
use crate::sides::{self, AtTheTop};

pub(super) fn bar(app: &AppView, window: &Window, cx: &mut Context<AppView>) -> impl IntoElement {
    let clear = sides::clearance(AtTheTop::Header, window, cx);
    // The choices of what the list shows and Create are one group, closer together than the bar sets what's in it.
    let choices = h_flex()
        .flex_none()
        .gap(look::Space::XSmall)
        .child(projects(app, cx))
        .child(archived(app, cx))
        .child(sort(app, cx))
        .child(
            look::button("home-create", look::ButtonKind::Main, look::ControlSize::Regular, "Create")
                .icon(IconName::Plus)
                // The dialog opens while another workspace is being made, and its Create waits.
                .off(app.current_project().is_none())
                .on_click(cx.listener(|t, _, window, cx| t.new_workspace_here(window, cx))),
        );
    look::bar(look::BarKind::Words, look::BarSize::Regular)
        .clear(clear.start, clear.end)
        .child(
            // It hides the strip it's in from the pointer, so on Windows a press here is an ordinary one in the window
            // rather than one on a title bar, and the search hears where it goes as it selects.
            div().flex_1().min_w_0().occlude().child(
                look::field("home-search", &app.home.search, look::FieldKind::Bare, look::ControlSize::Regular)
                    .icon(IconName::Search),
            ),
        )
        .child(choices)
}

fn filter(id: &'static str, icon: impl Into<Icon>, label: String) -> look::Button {
    look::button(id, look::ButtonKind::Quiet, look::ControlSize::Regular, label).icon(icon)
}

fn projects(app: &AppView, cx: &mut Context<AppView>) -> impl IntoElement {
    let current = app.home_project().cloned();
    let name = current.as_ref().and_then(|id| app.project(id)).map(|r| r.name.clone());
    let label = name.map_or_else(|| "All projects".to_string(), |name| format!("In {name}"));
    let choices: Vec<_> = app.records().projects().iter().map(|r| (r.id.clone(), r.name.clone())).collect();
    let this = cx.weak_entity();
    filter("home-repos", IconName::Folder, label).menu(
        gpui_kit::Anchor::TopLeft,
        move |menu: look::Menu, _: &mut Window, _| {
            let all = menu_item(&this, "All projects", current.is_none(), |t, cx| t.filter_home(None, cx));
            choices.iter().fold(menu.row(all).separator(), |menu, (id, name)| {
                let id = id.clone();
                let checked = current.as_ref() == Some(&id);
                menu.row(menu_item(&this, name, checked, move |t, cx| t.filter_home(Some(id.clone()), cx)))
            })
        },
    )
}

fn archived(app: &AppView, cx: &mut Context<AppView>) -> impl IntoElement {
    let current = app.home.archived;
    let this = cx.weak_entity();
    filter("home-archived", Lucide::Archive, super::archive_label(current).to_string()).menu(
        gpui_kit::Anchor::TopLeft,
        move |menu: look::Menu, _: &mut Window, _| {
            ArchiveFilter::ALL.into_iter().fold(menu, |menu, archived| {
                let pick = move |t: &mut AppView, cx: &mut Context<AppView>| t.filter_archived_in_home(archived, cx);
                menu.row(menu_item(&this, super::archive_label(archived), archived == current, pick))
            })
        },
    )
}

fn sort(app: &AppView, cx: &mut Context<AppView>) -> impl IntoElement {
    let current = app.home.sort;
    let this = cx.weak_entity();
    filter("home-sort", Lucide::ArrowUpDown, current.label().to_string()).menu(
        gpui_kit::Anchor::TopLeft,
        move |menu: look::Menu, _: &mut Window, _| {
            SORTS.into_iter().fold(menu, |menu, sort| {
                let pick = move |t: &mut AppView, cx: &mut Context<AppView>| t.sort_home(sort, cx);
                menu.row(menu_item(&this, sort.label(), sort == current, pick))
            })
        },
    )
}

fn menu_item(
    this: &WeakEntity<AppView>,
    label: &str,
    checked: bool,
    pick: impl Fn(&mut AppView, &mut Context<AppView>) + 'static,
) -> look::MenuRow {
    let this = this.clone();
    look::menu_row(label.to_string()).chosen(checked).on_choose(move |_, cx| {
        let _ = this.update(cx, |t, cx| pick(t, cx));
    })
}
