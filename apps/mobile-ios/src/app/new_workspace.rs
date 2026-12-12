use client_core::ClientError;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, v_flex};
use gpui_kit::{
    AnyElement, AppContext as _, Context, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div,
};
use look::{IconSize, IconSizing as _, RowSize, Type, Typeset as _};
use protocol::client::new_workspace::{NewWorkspaceCreate, NewWorkspaceMade};
use protocol::model::{HubKey, NewWorkspaceDraftToKeep, Repo, RepoId};

use super::{Creating, Followed, MobileApp};
use crate::chat::ChatView;
use crate::{chrome, safe_area};

impl MobileApp {
    pub(super) fn new_workspace_screen(
        &self,
        followed: &Followed,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let back = chrome::back(cx, |app, _, cx| app.show_panel(None, cx));
        let repos = followed.link.read(cx).snapshot().map_or_default(|records| records.repos().to_vec());
        let creating = followed.creating.as_ref().map(|creating| &creating.repo);
        let body = if repos.is_empty() {
            chrome::empty("No repositories", "Add one on the hub's computer, with roundhouse repo add.")
        } else {
            let bottom = safe_area::insets(window, cx).safe_area.bottom;
            let mut rows: Vec<AnyElement> = Vec::new();
            for repo in &repos {
                if several(&repo.name) {
                    rows.push(heading(&project(&repo.name), window, cx));
                    for (icon, name, at) in REPOSITORIES {
                        rows.push(Self::repository_row(icon, name, at, window, cx));
                    }
                } else {
                    if several_shown() {
                        rows.push(heading("Other projects", window, cx));
                    }
                    rows.push(Self::repo_row(repo, creating, window, cx));
                }
            }
            let list = v_flex().px(look::ROWS_INSET).pb(bottom).children(rows);
            div().id("repos").flex_1().min_h_0().overflow_y_scroll().child(list).into_any_element()
        };
        let error = self.error.clone().map(chrome::error);
        back.by_swiping(v_flex().size_full())
            .child(chrome::header("New workspace".into(), None, Some(&back), Vec::new(), window, cx))
            .children(error)
            .child(body)
            .into_any_element()
    }

    fn repo_row(repo: &Repo, creating: Option<&RepoId>, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let muted = look::colors(cx).text_muted;
        let this_one = creating == Some(&repo.id);
        let icon = if this_one { IconName::LoaderCircle } else { IconName::Folder };
        let at = repo
            .origin
            .checkout()
            .or_else(|| repo.origin.url().map(protocol::model::RepoUrl::as_str))
            .unwrap_or_default();
        let under = if this_one { "Starting a workspace…" } else { at }.to_string();
        let names = v_flex()
            .flex_1()
            .min_w_0()
            .child(div().typeset(Type::Body, window).truncate().child(repo.name.clone()))
            .child(div().typeset(Type::Detail, window).text_color(muted).truncate().child(under));
        let id = repo.id.clone();
        look::list_row(ElementId::Name(format!("repo-{}", repo.id).into()), RowSize::Large)
            .off(creating.is_some())
            .child(Icon::new(icon).sized(IconSize::Large, window).text_color(muted))
            .child(names)
            .on_click(cx.listener(move |app, _, window, cx| app.create_workspace(id.clone(), window, cx)))
            .into_any_element()
    }

    /// One of a project's repositories, in the design build's made-up cast.
    fn repository_row(icon: IconName, name: &'static str, at: &'static str, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let muted = look::colors(cx).text_muted;
        let names = v_flex()
            .flex_1()
            .min_w_0()
            .child(div().typeset(Type::Body, window).truncate().child(name))
            .child(div().typeset(Type::Detail, window).text_color(muted).truncate().child(at));
        look::list_row(ElementId::Name(format!("repository-{name}").into()), RowSize::Large)
            .child(Icon::new(icon).sized(IconSize::Large, window).text_color(muted))
            .child(names)
            .into_any_element()
    }

    /// The task is the followed hub's, so forgetting the hub, or pairing with it again, stops it.
    fn create_workspace(&mut self, repo: RepoId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.shown_key() else { return };
        let Some(followed) = self.followed.get_mut(&key) else { return };
        let link = followed.link.read(cx);
        let Some(hub) = link.is_ready().then(|| link.hub().clone()) else { return };
        if followed.creating.is_some() {
            return;
        }
        let made_of = NewWorkspaceDraftToKeep { repo_id: Some(repo.clone()), ..NewWorkspaceDraftToKeep::default() };
        let made = hub.ask(NewWorkspaceCreate { made_of, client_request_id: client_core::new_request_id() });
        let task = cx.spawn_in(window, async move |this, cx| {
            let made = made.recv().await;
            let _ = this.update_in(cx, |app, window, cx| app.created(&key, made, window, cx));
        });
        followed.creating = Some(Creating { repo, _task: task });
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
        let Some(followed) = self.followed.get_mut(key) else { return };
        followed.creating = None;
        let link = followed.link.clone();
        let NewWorkspaceMade { workspace, session, .. } = match made {
            Ok(made) => made,
            Err(e) => {
                self.error = Some(format!("Couldn't start the workspace: {e}").into());
                return;
            }
        };
        // The connection it was made on may have been replaced since, and another hub may show.
        if !self.shows(key) {
            return;
        }
        if let (Some(super::Panel::NewWorkspace), Some(hub)) = (self.open.panel, link.read(cx).ready()) {
            let chat = cx.new(|cx| ChatView::new(workspace, Some(session), hub, window, cx));
            self.open_chat(chat, window, cx);
        }
    }
}

/// The design build's made-up cast: the made-up hub's first project, drawn as Northwind with three repositories.
fn several_shown() -> bool {
    std::env::var("ROUNDHOUSE_BUILT").is_ok_and(|built| built.starts_with("p-"))
}

fn several(project: &str) -> bool {
    several_shown() && project == "roundhouse"
}

pub(super) fn project(name: &str) -> String {
    if several(name) { "Northwind".to_owned() } else { name.to_owned() }
}

const REPOSITORIES: [(IconName, &str, &str); 3] = [
    (IconName::Github, "ledger", "~/code/ledger"),
    (IconName::Github, "signals", "~/code/signals"),
    (IconName::Folder, "northwind-ios", "~/code/northwind-ios"),
];

fn heading(name: &str, window: &Window, cx: &gpui_kit::App) -> AnyElement {
    use look::Space;
    div()
        .h(RowSize::Small.height(window))
        .flex()
        .items_end()
        .px(Space::Medium)
        .pb(Space::XSmall)
        .typeset(Type::Detail, window)
        .emphasis()
        .text_color(look::colors(cx).text_muted)
        .child(name.to_owned())
        .into_any_element()
}
