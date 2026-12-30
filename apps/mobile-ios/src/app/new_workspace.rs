use client_core::ClientError;
use client_ui::CommandHandle;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, v_flex};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
};
use look::{IconSize, IconSizing as _, RowSize, Type, Typeset as _};
use protocol::client::new_workspace::NewWorkspaceMade;
use protocol::client::workspaces::WorkspacesClient;
use protocol::model::{
    AgentKind, ConfiguredProvider, HubKey, NewWorkspaceDraftToKeep, Project, ProjectId, ProviderName, Repository,
    RepositoryId, WorkspaceStatus,
};

use super::asking::Asking;
use super::{Creating, Followed, MobileApp};
use crate::chat::ChatView;
use crate::{chrome, safe_area};

impl Followed {
    fn creating_now(&self, cx: &App) -> Option<&Creating> {
        self.creating.as_ref().filter(|creating| creating.command.status(cx).is_waiting())
    }
}

impl MobileApp {
    pub(super) fn new_workspace_screen(
        &self,
        followed: &Followed,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let back = chrome::back(cx, |app, _, cx| app.show_panel(None, cx));
        let records = followed.link.read(cx).snapshot();
        let creating = followed.creating_now(cx);
        let body = if let Some(records) = records.filter(|r| !r.projects().is_empty()) {
            let bottom = safe_area::insets(window, cx).safe_area.bottom;
            let mut rows = Vec::new();
            rows.extend(Self::runs_on_row(records.providers(), followed.runs_on.as_ref(), window, cx));
            for project in records.projects() {
                let choices = records.repositories(&project.id).collect::<Vec<_>>();
                if choices.len() > 1 {
                    rows.push(
                        div()
                            .px(look::Space::Medium)
                            .py(look::Space::Small)
                            .typeset(Type::Detail, window)
                            .emphasis()
                            .text_color(look::colors(cx).text_muted)
                            .child(project.name.clone())
                            .into_any_element(),
                    );
                    for repository in choices {
                        rows.push(Self::project_row(
                            project,
                            Some(repository),
                            records.repository_label(repository),
                            creating,
                            window,
                            cx,
                        ));
                    }
                } else {
                    rows.push(Self::project_row(project, None, &project.name, creating, window, cx));
                }
            }
            let list = v_flex().px(look::ROWS_INSET).pb(bottom).children(rows);
            div().id("repos").flex_1().min_h_0().overflow_y_scroll().child(list).into_any_element()
        } else {
            chrome::empty("No repositories", "Add a project in the desktop app.")
        };
        let error = self.error.clone().map(chrome::error);
        back.by_swiping(safe_area::screen(window, cx))
            .child(chrome::header("New workspace".into(), None, Some(&back), Vec::new(), window, cx))
            .children(error)
            .child(body)
            .into_any_element()
    }

    /// Only on a hub with more than one provider.
    fn runs_on_row(
        providers: &[ConfiguredProvider],
        chosen: Option<&ProviderName>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if providers.len() < 2 {
            return None;
        }
        let label = chosen.map_or("Where each project runs", |name| {
            providers.iter().find(|p| p.name == *name).map_or(name.as_str(), ConfiguredProvider::label)
        });
        let choices: Vec<(ProviderName, SharedString)> =
            providers.iter().map(|p| (p.name.clone(), p.label().to_owned().into())).collect();
        let names =
            v_flex().flex_1().min_w_0().child(div().typeset(Type::Body, window).truncate().child("Runs on")).child(
                div()
                    .typeset(Type::Detail, window)
                    .text_color(look::colors(cx).text_muted)
                    .truncate()
                    .child(label.to_owned()),
            );
        let row = look::list_row("runs-on", RowSize::Large).child(names).on_click(cx.listener(move |app, _, _, cx| {
            app.ask(Some(Asking::Provider { providers: choices.clone() }), cx);
        }));
        Some(row.into_any_element())
    }

    pub(super) fn run_on(&mut self, provider: Option<ProviderName>, cx: &mut Context<Self>) {
        if let Some(followed) = self.followed_mut() {
            followed.runs_on = provider;
            followed.asking = None;
        }
        cx.notify();
    }

    fn project_row(
        project: &Project,
        repository: Option<&Repository>,
        label: &str,
        creating: Option<&Creating>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let muted = look::colors(cx).text_muted;
        let this_one = creating
            .is_some_and(|job| job.project == project.id && job.repository.as_ref() == repository.map(|r| &r.id));
        let icon = if this_one { IconName::LoaderCircle } else { IconName::Folder };
        let origin = repository.map_or(&project.origin, |repo| &repo.origin);
        let at = origin.checkout().or_else(|| origin.url().map(protocol::model::RepoUrl::as_str)).unwrap_or_default();
        let under = if this_one { "Starting a workspace…" } else { at }.to_string();
        let names = v_flex()
            .flex_1()
            .min_w_0()
            .child(div().typeset(Type::Body, window).truncate().child(label.to_owned()))
            .child(div().typeset(Type::Detail, window).text_color(muted).truncate().child(under));
        let id = project.id.clone();
        let repository_id = repository.map(|repo| repo.id.clone());
        let row_id =
            repository_id.as_ref().map_or_else(|| format!("repo-{}", project.id), |id| format!("repository-{id}"));
        let label = SharedString::from(label.to_owned());
        look::list_row(ElementId::Name(row_id.into()), RowSize::Large)
            .off(creating.is_some())
            .child(Icon::new(icon).sized(IconSize::Large, window).text_color(muted))
            .child(names)
            .on_click(cx.listener(move |app, _, window, cx| {
                app.start_workspace(id.clone(), repository_id.clone(), label.clone(), window, cx);
            }))
            .into_any_element()
    }

    /// Asks which agent first, when the hub has more than one configured for the provider.
    fn start_workspace(
        &mut self,
        project: ProjectId,
        repository: Option<RepositoryId>,
        named: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(followed) = self.followed() else { return };
        let records = followed.link.read(cx).snapshot();
        let provider = followed.runs_on.clone().unwrap_or_else(|| {
            records
                .as_ref()
                .and_then(|r| r.project(&project).and_then(|p| r.provider_configurations().default_for(p).cloned()))
                .unwrap_or_else(|| ProviderName::from(ProviderName::LOCAL))
        });
        let empty = client_core::Agents::default();
        let fallback = records.as_ref().map_or(&empty, |r| r.agents());
        let catalog = followed.models.catalog().ok().flatten();
        if catalog.as_ref().is_some_and(|c| c.is_checking_agents(&provider)) {
            self.say("Loading models…".into(), cx);
            return;
        }
        let available = followed.models.available_agents(&provider, fallback);
        if available.is_empty() && catalog.is_some() {
            self.say("No agents configured. Connect an account in Settings.".into(), cx);
            return;
        }
        if available.len() < 2 {
            let agent = available.first().map(|a| a.kind);
            return self.create_workspace(project, repository, agent, window, cx);
        }
        let agents = available.into_iter().map(|a| (a.kind, a.name.into())).collect();
        self.ask(Some(Asking::Agent { project, repository, named, agents }), cx);
    }

    /// Forgetting or pairing again drops the observer. The original connection owns the attempt.
    pub(super) fn create_workspace(
        &mut self,
        project: ProjectId,
        repository_id: Option<RepositoryId>,
        agent: Option<AgentKind>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(key) = self.shown_key() else { return };
        let Some(followed) = self.followed.get_mut(&key) else { return };
        let link = followed.link.read(cx);
        let Some(hub) = link.is_ready().then(|| link.hub().clone()) else { return };
        if followed.creating_now(cx).is_some() {
            return;
        }
        let made_of = NewWorkspaceDraftToKeep {
            agent,
            repository_id: repository_id.clone(),
            project_id: Some(project.clone()),
            provider: followed.runs_on.clone(),
            ..NewWorkspaceDraftToKeep::default()
        };
        let request = client_core::new_workspace_request(made_of, None);
        let command = CommandHandle::new(cx);
        let (this, window) = (cx.weak_entity(), window.window_handle());
        command.start_outcome(
            || hub.send(|api: WorkspacesClient| api.create(request)),
            move |made, cx| {
                let _ = window.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |app, cx| app.created(&key, made, window, cx));
                });
            },
            cx,
        );
        followed.creating = Some(Creating { project, repository: repository_id, command });
        self.error = None;
        cx.notify();
    }

    fn created(
        &mut self,
        key: &HubKey,
        made: Result<NewWorkspaceMade, ClientError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        let Some(followed) = self.followed.get(key) else { return };
        let link = followed.link.clone();
        let NewWorkspaceMade { workspace, first_chat, .. } = match made {
            Ok(made) => made,
            Err(e) => {
                self.error = Some(client_core::refusals::couldnt("start the workspace", &e).into());
                return;
            }
        };
        // The connection it was made on may have been replaced since, and another hub may show.
        if !self.shows(key) {
            return;
        }
        if let (Some(super::Panel::NewWorkspace), Some(hub)) = (self.open.panel, link.read(cx).ready()) {
            let records = hub.feed.snapshot();
            let row = match records.workspace(&workspace.id) {
                Some(row) if row.status != WorkspaceStatus::Creating => row.clone(),
                _ if records.workspace_missing(&workspace.id) => return self.show_panel(None, cx),
                _ => (&workspace).into(),
            };
            if !crate::hub_link::listed(&row) {
                return self.show_panel(None, cx);
            }
            let chat = cx.new(|cx| ChatView::new(row, Some(first_chat), hub, window, cx));
            self.open_chat(chat, window, cx);
        }
    }
}
