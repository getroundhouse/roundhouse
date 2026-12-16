use client_core::records::Snapshot;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, IconName, h_flex};
use gpui_kit::{Context, InteractiveElement as _, IntoElement, ParentElement, Styled, WeakEntity, Window, div};
use protocol::client::projects::ProjectList;
use protocol::model::ProjectId;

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

fn project_choices(records: &Snapshot, names: Option<&ProjectList>) -> Vec<(ProjectId, String)> {
    match names {
        // The names can arrive before Create has the project it needs for the dialog.
        Some(list) => list
            .projects
            .iter()
            .filter(|row| records.project(&row.id).is_some())
            .map(|row| (row.id.clone(), row.name.clone()))
            .collect(),
        None => records.projects().iter().map(|r| (r.id.clone(), r.name.clone())).collect(),
    }
}

fn projects(app: &AppView, cx: &mut Context<AppView>) -> impl IntoElement {
    let current = app.home_project().cloned();
    let names = app.project_names.as_ref().and_then(|watch| watch.current().ok().flatten());
    let choices = project_choices(app.records(), names.as_ref().map(|names| names.value.as_ref()));
    let name = current.as_ref().and_then(|id| {
        // A filter picked before the watch opened can already have a record.
        choices.iter().find(|(key, _)| key == id).map(|(_, name)| name).or_else(|| app.project(id).map(|p| &p.name))
    });
    let label = name.map_or_else(|| "All projects".to_string(), |name| format!("In {name}"));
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

#[cfg(test)]
mod tests {
    use client_core::records::HubRecords;
    use protocol::client::HubNotice;
    use protocol::client::projects::Summary;
    use protocol::model::Rev;

    use super::*;

    #[test]
    fn home_only_offers_projects_create_can_select_in_either_arrival_order() {
        let mut records = HubRecords::default();
        let mut names = ProjectList { through: Rev::new(2), projects: Vec::new() };
        let mut a = protocol::fixtures::project("a");
        a.rev = Rev::new(1);
        let mut b = protocol::fixtures::project("b");
        b.rev = Rev::new(2);
        records.apply_notice(HubNotice::Project(a.clone()));
        let only_a = records.snapshot();
        assert_eq!(project_choices(&only_a, None), [(a.id.clone(), a.name.clone())]);
        records.apply_notice(HubNotice::Project(b.clone()));
        let both = records.snapshot();
        names.projects.push(Summary { id: a.id.clone(), name: "Alpha".into(), revision: a.rev });
        let first = (a.id, "Alpha".to_string());
        assert_eq!(project_choices(&both, Some(&names)), std::slice::from_ref(&first));
        names.projects.push(Summary { id: b.id.clone(), name: "Beta".into(), revision: b.rev });
        assert_eq!(project_choices(&only_a, Some(&names)), std::slice::from_ref(&first));
        let offered = project_choices(&both, Some(&names));
        assert_eq!(offered, [first, (b.id.clone(), "Beta".into())]);
        assert_eq!(both.project(&offered[1].0), Some(&b));
    }
}
