//! The hub's archived projects are reached from the Projects heading, including through search.
use client_core::records::Snapshot;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    App, Div, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Styled as _, TestSupportExt as _,
    Window, div, px,
};
use look::{ButtonKind, ControlSize, IconSize, IconSizing as _, Lined as _, Space, Type, Typeset as _};
use protocol::model::Project;

use super::project::{Manage, ProjectAction};
use super::{Body, OfHub, Page, PageId, Section, account_row, layout};

pub(super) fn sections(hub: &OfHub, chosen: Option<&PageId>) -> Vec<Section> {
    let mut sections = super::settings_view::sections(hub);
    if hub.records.archived_projects().is_empty() && chosen != Some(&PageId::ArchivedProjects) {
        return sections;
    }
    let page = Archive { records: hub.records.clone(), manage: hub.manage.clone(), disabled: hub.asking.is_none() };
    let archived = Page {
        id: PageId::ArchivedProjects,
        name: "Archived projects".into(),
        icon: Lucide::Archive,
        body: Body::Own {
            about: "Archived projects Restore Delete permanently",
            draw: Box::new(move |within| {
                ArchivePage { page: page.clone(), compact: within.width < px(650.0) }.into_any_element()
            }),
        },
    };
    if let Some(projects) = sections.iter_mut().find(|section| section.heading == "Projects") {
        projects.pages.push(archived);
    } else {
        sections.push(Section { heading: "Projects", pages: vec![archived] });
    }
    sections
}

#[derive(Clone)]
struct Archive {
    records: Snapshot,
    manage: Manage,
    disabled: bool,
}

#[derive(IntoElement)]
struct ArchivePage {
    page: Archive,
    compact: bool,
}

impl RenderOnce for ArchivePage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut projects = self.page.records.archived_projects().iter().collect::<Vec<_>>();
        projects.sort_by_key(|p| std::cmp::Reverse(p.archived_at_ms));
        let colors = look::colors(cx);
        let title = v_flex().gap(Space::Small).child(layout::title("Archived projects", window)).children(
            (!projects.is_empty()).then(|| {
                div().text_color(colors.text_muted).child("Restoring a project leaves its workspaces archived.")
            }),
        );
        let content = layout::page(layout::RECORDS).gap(Space::XXLarge).child(title);
        if projects.is_empty() {
            return content.child(
                div()
                    .id("no-archived-projects")
                    .test_support()
                    .h(px(160.0))
                    .child(look::nothing_to_show("No archived projects")),
            );
        }
        let muted = || div().typeset(Type::Detail, window).text_color(colors.text_muted);
        let header = h_flex()
            .gap(Space::Large)
            .line_under(cx)
            .pb(Space::Medium)
            .child(muted().flex_1().child("Project"))
            .child(muted().w(px(152.0)).child("Workspaces"))
            .child(muted().w(px(144.0)).child("Archived"))
            .child(div().w(px(132.0)));
        content.child(
            v_flex()
                .children((!self.compact).then_some(header))
                .children(projects.into_iter().map(|project| self.row(project, window, cx))),
        )
    }
}

impl ArchivePage {
    fn row(&self, project: &Project, window: &Window, cx: &App) -> Div {
        let colors = look::colors(cx);
        let name = h_flex()
            .flex_1()
            .min_w_0()
            .gap(Space::Medium)
            .child(Icon::new(Lucide::Folder).sized(IconSize::Large, window).text_color(colors.text_muted))
            .child(div().truncate().child(project.name.clone()));
        let (id, act) = (project.id.clone(), self.page.manage.clone());
        let restore =
            look::button(format!("restore-project-{id}"), ButtonKind::Outlined, ControlSize::Small, "Restore")
                .off(self.page.disabled)
                .on_click(move |_, window, cx| act(ProjectAction::Restore(id.clone()), window, cx));
        let (id, act) = (project.id.clone(), self.page.manage.clone());
        let menu = account_row::menu(
            format!("archive-more-{id}").into(),
            &project.name,
            self.page.disabled,
            move |menu, _, _| {
                let (view, project, delete, id) = (act.clone(), id.clone(), act.clone(), id.clone());
                menu.row(
                    look::menu_row("View workspaces")
                        .icon(Lucide::LayoutGrid)
                        .on_choose(move |window, cx| view(ProjectAction::View(project.clone()), window, cx)),
                )
                .separator()
                .row(
                    look::menu_row("Delete permanently…")
                        .icon(Lucide::Trash)
                        .removes()
                        .on_choose(move |window, cx| delete(ProjectAction::Delete(id.clone()), window, cx)),
                )
            },
        );
        let count = self.page.records.workspaces().iter().filter(|w| w.project_id == project.id).count();
        let count = match count {
            0 => "No workspaces".to_string(),
            1 => "1 workspace".to_string(),
            n => format!("{n} workspaces"),
        };
        let when = project
            .archived_at_ms
            .and_then(|ms| {
                if look::days_apart(ms, look::now_ms(cx), cx) == Some(0) {
                    Some("Today".to_owned())
                } else {
                    look::date(ms, cx)
                }
            })
            .unwrap_or_default();
        h_flex()
            .gap(Space::Large)
            .line_under(cx)
            .py(Space::Small)
            .child(name)
            .children((!self.compact).then(|| div().w(px(152.0)).text_color(colors.text_muted).child(count)))
            .children((!self.compact).then(|| div().w(px(144.0)).text_color(colors.text_muted).child(when)))
            .child(h_flex().w(px(132.0)).justify_end().gap(Space::Small).child(restore).child(menu))
    }
}
