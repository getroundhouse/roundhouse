use std::path::Path;

use client_core::add_project::{PickedRepository, accounts_connected};
use gpui_kit::{App, Context, Window};
use protocol::client::github_repositories::{ListRepositoryOwners, RepositoryOwner, RepositoryVisibility};
use protocol::client::records::{GithubTarget, NewGithub, RepositoryChoice};
use protocol::model::RepositoryId;

use super::Adding;

pub(super) enum Page {
    Main,
    Link(Folder),
    Existing(Folder),
    New(Editor),
}

impl Page {
    pub(super) fn choosing(&self) -> bool {
        matches!(self, Self::Existing(_))
    }
}

#[derive(Clone)]
pub(super) struct Folder {
    pub path: String,
    pub repository: Option<RepositoryId>,
    pub initialize: bool,
    pub index: Option<usize>,
}

impl Folder {
    fn linked(&self, github: GithubTarget) -> RepositoryChoice {
        RepositoryChoice::SetUpFolder {
            path: self.path.clone(),
            initialize: self.initialize,
            repository: self.repository.clone(),
            github: Some(github),
        }
    }
}

pub(super) struct Editor {
    pub folder: Option<Folder>,
    pub edit: Option<usize>,
    pub owner: Option<RepositoryOwner>,
    pub visibility: RepositoryVisibility,
    pub parent: Option<String>,
    pub failed: bool,
}

impl Adding {
    pub(super) fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.clear_focus();
        self.page = match &self.page {
            Page::New(Editor { folder: Some(folder), .. }) | Page::Existing(folder) => Page::Link(folder.clone()),
            Page::New(_) | Page::Link(_) | Page::Main => Page::Main,
        };
        self.hovered_folder = None;
        if matches!(self.page, Page::Main) {
            self.search.update(cx, |field, cx| field.focus(window, cx));
        }
        cx.notify();
    }

    pub(super) fn new_repository(
        &mut self,
        folder: Option<Folder>,
        edit: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let previous = edit.or_else(|| folder.as_ref()?.index).and_then(|i| self.state.selected().get(i));
        let create = previous.and_then(|r| match &r.choice {
            RepositoryChoice::NewGithub { create }
            | RepositoryChoice::SetUpFolder { github: Some(GithubTarget::New { create }), .. } => Some(create),
            RepositoryChoice::NewLocal { .. }
            | RepositoryChoice::Github { .. }
            | RepositoryChoice::Folder { .. }
            | RepositoryChoice::SetUpFolder { .. } => None,
        });
        let mut name = folder.as_ref().and_then(|f| Path::new(&f.path).file_name()?.to_str()).unwrap_or_default();
        if let Some(r) = previous.filter(|_| edit.is_some() || create.is_some()) {
            name = r.name.rsplit('/').next().unwrap_or_default();
        }
        self.repository_name.update(cx, |field, cx| {
            field.set_value(name.to_owned(), window, cx);
            field.focus(window, cx);
        });
        let owner = self
            .owners
            .as_ref()
            .and_then(|owners| match create {
                Some(spec) => {
                    owners.iter().find(|o| o.account == spec.account && o.login.as_str() == spec.repository.owner())
                }
                None if edit.is_some() => None,
                None => owners.first(),
            })
            .cloned();
        self.page = Page::New(Editor {
            folder,
            edit,
            owner,
            visibility: create.map_or(RepositoryVisibility::Private, |spec| spec.visibility),
            parent: self.clones.as_ref().and_then(|s| s.folder.clone()),
            failed: false,
        });
        if self.owners.is_none() {
            if accounts_connected(&self.records) {
                self.read_owners(cx);
            } else {
                self.owners = Some(Vec::new());
            }
        }
        cx.notify();
    }

    pub(super) fn check_support(&self, cx: &mut Context<Self>) {
        let reply = self.hub.ask(ListRepositoryOwners { include_github: false });
        cx.spawn(async move |this, cx| {
            let result = reply.recv().await;
            if result.is_ok() {
                let _ = this.update(cx, |this, cx| {
                    this.can_create = true;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn read_owners(&self, cx: &mut Context<Self>) {
        let reply = self.hub.ask(ListRepositoryOwners { include_github: true });
        cx.spawn(async move |this, cx| {
            let result = reply.recv().await;
            let _ = this.update(cx, |this, cx| {
                if result.as_ref().is_err_and(client_core::ClientError::is_unsupported) {
                    this.can_create = false;
                    this.page = Page::Main;
                    cx.notify();
                    return;
                }
                if this.owners.is_some() {
                    return;
                }
                if let Page::New(editor) = &mut this.page {
                    editor.failed = result.is_err();
                    editor.owner = result.as_ref().ok().and_then(|list| list.owners.first().cloned());
                }
                this.owners = result.ok().map(|list| list.owners);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn name_problem(&self, editor: &Editor, cx: &App) -> Option<&'static str> {
        let value = self.repository_name.read(cx).value();
        let name = value.trim();
        if name.is_empty() {
            return None;
        }
        if name.eq_ignore_ascii_case(".git")
            || name.chars().any(char::is_control)
            || Path::new(name).file_name().and_then(|n| n.to_str()) != Some(name)
        {
            return Some("Choose a repository name that can be used as a folder name.");
        }
        if let Some(owner) = &editor.owner
            && protocol::model::GithubRepositoryName::try_from(format!("{}/{name}", owner.login)).is_err()
        {
            return Some("Use letters A–Z, numbers, dots, hyphens or underscores for a GitHub repository name.");
        }
        None
    }

    pub(super) fn draft(&self, cx: &App) -> Option<PickedRepository> {
        let Page::New(editor) = &self.page else { return None };
        let value = self.repository_name.read(cx).value();
        let name = value.trim();
        if name.is_empty() || self.name_problem(editor, cx).is_some() {
            return None;
        }
        if let Some(owner) = &editor.owner {
            let name = format!("{}/{name}", owner.login);
            let create = NewGithub {
                account: owner.account.clone(),
                repository: name.clone().try_into().ok()?,
                visibility: editor.visibility,
            };
            let choice = match &editor.folder {
                Some(folder) => folder.linked(GithubTarget::New { create }),
                None => RepositoryChoice::NewGithub { create },
            };
            Some(PickedRepository { name, choice })
        } else if editor.folder.is_none() && editor.parent.is_some() && (self.owners.is_some() || editor.failed) {
            Some(PickedRepository {
                name: name.to_owned(),
                choice: RepositoryChoice::NewLocal { name: name.to_owned() },
            })
        } else {
            None
        }
    }

    pub(super) fn finish_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.draft(cx) else { return };
        let Page::New(editor) = &self.page else { return };
        if editor.owner.is_none()
            && let Some(settings) = &mut self.clones
        {
            settings.folder.clone_from(&editor.parent);
        }
        let edit = editor.edit.or_else(|| editor.folder.as_ref()?.index);
        self.stage(row, edit, window, cx);
    }

    pub(super) fn choose(&mut self, mut row: PickedRepository, window: &mut Window, cx: &mut Context<Self>) {
        if let Page::Existing(folder) = &self.page
            && let RepositoryChoice::Github { id } = row.choice
        {
            row.choice = folder.linked(GithubTarget::Existing { id });
            self.stage(row, folder.index, window, cx);
        } else {
            self.toggle(row, window, cx);
        }
    }

    fn stage(&mut self, row: PickedRepository, index: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        if let RepositoryChoice::SetUpFolder { repository: Some(id), .. } = &row.choice {
            self.remove.retain(|repo| repo != id);
        }
        if let Some(index) = index {
            self.state.replace(index, row);
        } else if !self.state.selected().iter().any(|r| r.choice == row.choice) {
            self.state.toggle(row);
        }
        self.page = Page::Main;
        self.hovered_folder = None;
        self.scroll.scroll_to_item(0, gpui_kit::ScrollStrategy::Top);
        self.suggest(window, cx);
        self.search.update(cx, |field, cx| field.focus(window, cx));
    }
}
