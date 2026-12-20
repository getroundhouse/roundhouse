//! Project-wide settings and the repositories a new workspace can use.

use std::rc::Rc;

use client_core::Hub;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, RenderOnce, Styled as _, Window, px};
use protocol::model::{Project, ProjectId};

use super::account_row::{self, Columns, Picture, Row};
use super::lists::list;
use super::{Body, OfHub, Page, PageId, layout, rename, rows};

pub(crate) enum ProjectAction {
    Manage(ProjectId),
    Remove(protocol::model::RepositoryId),
    Archive(ProjectId),
    Restore(ProjectId),
    Delete(ProjectId),
    View(ProjectId),
}
pub(crate) type Manage = Rc<dyn Fn(ProjectAction, &mut Window, &mut App)>;

pub(super) fn pages(hub: &OfHub) -> Vec<Page> {
    hub.records
        .projects()
        .iter()
        .flat_map(|project| {
            let general = General {
                manage: hub.manage.clone(),
                project: project.clone(),
                hub: hub.asking.as_ref().map(|asking| asking.hub.clone()),
                records: hub.records.clone(),
            };
            let project_id = project.id.clone();
            let manage = hub.manage.clone();
            let disabled = hub.asking.is_none();
            let records = hub.records.clone();
            let page = |id, about, draw| Page {
                id,
                name: project.name.clone().into(),
                icon: Lucide::Folder,
                body: Body::Own { about, draw },
            };
            [
                page(
                    PageId::ProjectGeneral(project.id.clone()),
                    "General Project name Rename GitHub account Hub default Archive project",
                    Box::new(move |_| general.clone().into_any_element()),
                ),
                page(
                    PageId::Repositories(project.id.clone()),
                    "Repositories Manage repositories Remove from project Location",
                    Box::new(move |within| {
                        Repositories {
                            project: project_id.clone(),
                            manage: manage.clone(),
                            disabled,
                            records: records.clone(),
                            columns: (within.width >= px(580.0)).then_some(COLUMNS),
                        }
                        .into_any_element()
                    }),
                ),
                super::workspace_scripts::page(project, hub),
                super::machines::page(project, hub),
                super::tool_servers::page(project, hub),
            ]
        })
        .collect()
}

#[derive(Clone, IntoElement)]
struct General {
    manage: Manage,
    project: Project,
    hub: Option<Hub>,
    records: client_core::records::Snapshot,
}

#[derive(IntoElement)]
struct Repositories {
    project: ProjectId,
    manage: Manage,
    disabled: bool,
    records: client_core::records::Snapshot,
    columns: Option<Columns>,
}

#[derive(Default)]
struct Saving {
    pending: bool,
    failure: Option<String>,
}

impl General {
    fn name(&self, window: &mut Window, cx: &mut App) -> gpui_kit::Div {
        let project = self.project.clone();
        let hub = self.hub.clone();
        let key = format!("project-name-{}-{}", project.id, project.name);
        let state = window.use_keyed_state(format!("{key}-saving"), cx, |_, _| Saving::default());
        let disabled = state.read(cx).pending || hub.is_none();
        let failure = state.read(cx).failure.clone();
        let control = rename::field(key, "project-name", &project.name, disabled, window, cx, move |name, cx| {
            let Some(hub) = &hub else { return };
            state.update(cx, |saving, cx| {
                if saving.pending {
                    return;
                }
                saving.pending = true;
                saving.failure = None;
                cx.notify();
                let reply = hub.rename_project(project.id.clone(), name);
                cx.spawn(async move |this, cx| {
                    let failure = reply.recv().await.err().map(|e| e.to_string());
                    let _ = this.update(cx, |saving, cx| {
                        saving.pending = false;
                        saving.failure = failure;
                        cx.notify();
                    });
                })
                .detach();
            });
        });
        rows::setting("Project name", "What the sidebar calls this project.", control, window, cx)
            .children(failure.map(|why| look::banner(look::BannerKind::Error).child(why)))
    }
}

impl RenderOnce for General {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let name = self.name(window, cx);
        let github = super::git::project_account(&self.project, &self.records, self.hub.as_ref(), window, cx);
        let archive =
            look::button("archive-project", look::ButtonKind::Outlined, look::ControlSize::Regular, "Archive project")
                .icon(Lucide::Archive)
                .off(self.hub.is_none())
                .on_click(move |_, window, cx| {
                    (self.manage)(ProjectAction::Archive(self.project.id.clone()), window, cx);
                });
        let archive = rows::setting(
            "Archive project",
            "Hide this project and archive its workspaces. You can restore it later.",
            archive,
            window,
            cx,
        );
        layout::page(layout::FORM)
            .gap(look::Space::Small)
            .child(h_flex().child(layout::title("General", window)))
            .child(v_flex().child(name).child(github).child(archive))
    }
}

const COLUMNS: Columns = Columns { how: px(276.0), detail: px(0.0) };

impl Repositories {
    fn rows(&self, window: &Window, cx: &App) -> Vec<AnyElement> {
        self.records
            .repositories(&self.project)
            .map(|repo| {
                let github = self.records.github_name(&repo.link);
                let picture = if github.is_some() { Lucide::Github } else { Lucide::Folder };
                let (act, id) = (self.manage.clone(), repo.id.clone());
                let menu = account_row::menu(
                    format!("repository-more-{id}").into(),
                    &repo.name,
                    self.disabled,
                    move |menu, _, _| {
                        let (act, id) = (act.clone(), id.clone());
                        menu.row(
                            look::menu_row("Remove from project…")
                                .icon(Lucide::CircleMinus)
                                .on_choose(move |window, cx| act(ProjectAction::Remove(id.clone()), window, cx)),
                        )
                    },
                );
                let row = Row {
                    id: format!("project-row-{}", repo.id).into(),
                    picture: Picture::Mark(picture),
                    name: github.map_or_else(|| repo.name.clone(), ToString::to_string),
                    dim: false,
                    default: false,
                    how: Some(repo.origin.checkout().unwrap_or("Managed by Roundhouse").to_owned().into()),
                    detail: None,
                    menu: Some(menu),
                    card: None,
                    under: Vec::new(),
                };
                account_row::record(row, self.columns, false, window, cx)
            })
            .collect()
    }
}

impl RenderOnce for Repositories {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let rows = self.rows(window, cx);
        let headings = account_row::headings(["Repository", "Location", ""], self.columns, rows.is_empty(), window, cx);
        let manage = look::button(
            "project-manage-repositories",
            look::ButtonKind::Main,
            look::ControlSize::Regular,
            "Manage repositories",
        )
        .off(self.disabled || rows.is_empty())
        .on_click(move |_, window, cx| (self.manage)(ProjectAction::Manage(self.project.clone()), window, cx));
        layout::page(layout::RECORDS)
            .child(layout::header("Repositories", manage, window))
            .child(v_flex().children(headings).child(list(cx).children(rows)))
    }
}
