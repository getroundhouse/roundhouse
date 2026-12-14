//! A project's name and the repositories a new workspace can use.

use std::rc::Rc;

use client_core::Hub;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::v_flex;
use gpui_kit::{
    AnyElement, App, AppContext as _, Entity, IntoElement, ParentElement as _, RenderOnce, Styled as _, Subscription,
    Window, div, px,
};
use protocol::client::records::ProjectRename;
use protocol::model::{Project, ProjectId};

use super::account_row::{self, COLUMN_WIDTH, Columns, Picture, Row};
use super::field::setting_field;
use super::lists::{heading, list};
use super::{Body, OfHub, Page, PageId};

pub(crate) type Manage = Rc<dyn Fn(ProjectId, &mut Window, &mut App)>;

pub(super) fn pages(hub: &OfHub) -> Vec<Page> {
    hub.records
        .projects()
        .iter()
        .flat_map(|project| {
            let page = ProjectPage {
                project: project.clone(),
                manage: hub.manage.clone(),
                hub: hub.asking.as_ref().map(|asking| asking.hub.clone()),
                records: hub.records.clone(),
            };
            let draw = Box::new(move |_: &super::Within| page.clone().into_any_element());
            let repositories = Page {
                id: PageId::Project(project.id.clone()),
                name: project.name.clone().into(),
                icon: Lucide::Folder,
                body: Body::Own { about: "Name Repositories Manage repositories", draw },
            };
            [repositories, super::machines::page(project, hub)]
        })
        .collect()
}

#[derive(Clone, IntoElement)]
struct ProjectPage {
    project: Project,
    hub: Option<Hub>,
    manage: Manage,
    records: client_core::records::Snapshot,
}

struct Editing {
    input: Entity<InputState>,
    _events: Subscription,
    failure: Option<String>,
}

impl ProjectPage {
    fn rows(&self, window: &Window, cx: &App) -> Vec<AnyElement> {
        let columns = Columns { how: px(230.0), detail: px(40.0) };
        self.records
            .repositories(&self.project.id)
            .map(|repo| {
                let github = self.records.github_name(&repo.link);
                let picture = if github.is_some() { Lucide::Github } else { Lucide::Folder };
                let row = Row {
                    id: format!("project-row-{}", repo.id).into(),
                    picture: Picture::Mark(picture),
                    name: github.map_or_else(|| repo.name.clone(), ToString::to_string),
                    dim: false,
                    default: false,
                    how: Some(repo.origin.checkout().unwrap_or("Managed by Roundhouse").to_owned().into()),
                    detail: None,
                    menu: None,
                    card: None,
                    under: Vec::new(),
                };
                account_row::row(row, columns, window, cx)
            })
            .collect()
    }

    fn editor(&self, window: &mut Window, cx: &mut App) -> Entity<Editing> {
        let project = self.project.clone();
        let hub = self.hub.clone();
        window.use_keyed_state(format!("project-name-{}-{}", project.id, project.name), cx, move |window, cx| {
            let input = cx.new(|cx| InputState::new(window, cx).default_value(project.name.clone()));
            let events =
                cx.subscribe_in(&input, window, move |this: &mut Editing, field, event: &InputEvent, window, cx| {
                    if !matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                        return;
                    }
                    let name = field.read(cx).value().trim().to_owned();
                    if name.is_empty() {
                        field.update(cx, |input, cx| input.set_value(project.name.clone(), window, cx));
                        return;
                    }
                    let Some(hub) = &hub else { return };
                    if name == project.name {
                        return;
                    }
                    let reply = hub.ask(ProjectRename { id: project.id.clone(), name });
                    this.failure = None;
                    cx.spawn(async move |this, cx| {
                        if let Err(e) = reply.recv().await {
                            let _ = this.update(cx, |this, cx| {
                                this.failure = Some(e.to_string());
                                cx.notify();
                            });
                        }
                    })
                    .detach();
                });
            Editing { input, _events: events, failure: None }
        })
    }
}

impl RenderOnce for ProjectPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let editor = self.editor(window, cx);
        let input = editor.read(cx).input.clone();
        let failure = editor.read(cx).failure.clone();
        let name = v_flex()
            .child(heading("Name", None, "What the sidebar calls the project.", None, window, cx))
            .child(div().max_w(px(320.0)).child(setting_field("Name", "project-name", &input).off(self.hub.is_none())))
            .children(failure.map(|why| look::banner(look::BannerKind::Error).child(why)));
        let rows = self.rows(window, cx);
        let says = if rows.len() > 1 {
            "Each workspace works in one of these, chosen as it's made."
        } else {
            "Where the project's files are kept. Add another to work on them together."
        };
        let manage = look::button(
            "project-manage-repositories",
            look::ButtonKind::Outlined,
            look::ControlSize::Regular,
            "Manage repositories",
        )
        .off(self.hub.is_none() || rows.is_empty())
        .on_click(move |_, window, cx| (self.manage)(self.project.id.clone(), window, cx));
        let repositories = v_flex()
            .child(heading("Repositories", None, says, Some(manage.into_any_element()), window, cx))
            .child(list(cx).children(rows));
        v_flex()
            .w_full()
            .max_w(COLUMN_WIDTH)
            .pb(look::Space::Large)
            .gap(look::Space::XXLarge)
            .child(name)
            .child(repositories)
    }
}
