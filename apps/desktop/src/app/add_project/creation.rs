use std::path::Path;

use client_core::add_project::{PickedRepository, accounts_connected};
use client_ui::QueryHandle;
use gpui_kit::{App, Context, Window};
use protocol::client::Outcome;
use protocol::client::github_repositories::{RepositoryOwner, RepositoryVisibility};
use protocol::client::projects::ProjectsClient;
use protocol::client::records::{GithubTarget, NewGithub, RepositoryChoice};
use protocol::model::{GithubAccountId, RepositoryId};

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
    pub owner: Owner,
    pub visibility: RepositoryVisibility,
    pub parent: Option<String>,
}

/// Where a new repository goes, which can be chosen before the owners have been read.
#[derive(Clone, PartialEq, Eq)]
pub(super) enum Owner {
    /// The first the hub lists, until one is chosen.
    First,
    NotOnGithub,
    Named {
        account: GithubAccountId,
        login: String,
    },
}

impl Owner {
    pub(super) fn named(owner: &RepositoryOwner) -> Self {
        Self::Named { account: owner.account.clone(), login: owner.login.to_string() }
    }

    fn found<'a>(&self, owners: &'a [RepositoryOwner]) -> Option<&'a RepositoryOwner> {
        match self {
            Self::First => owners.first(),
            Self::NotOnGithub => None,
            Self::Named { account, login } => {
                owners.iter().find(|owner| &owner.account == account && owner.login.as_str() == login)
            }
        }
    }
}

pub(super) enum Owners<'a> {
    Reading,
    Failed,
    Read(&'a [RepositoryOwner]),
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
        let owner = match create {
            Some(spec) => Owner::Named { account: spec.account.clone(), login: spec.repository.owner().to_owned() },
            None if edit.is_some() => Owner::NotOnGithub,
            None => Owner::First,
        };
        self.page = Page::New(Editor {
            folder,
            edit,
            owner,
            visibility: create.map_or(RepositoryVisibility::Private, |spec| spec.visibility),
            parent: self.clones.as_ref().and_then(|s| s.folder.clone()),
        });
        match &self.owners {
            Some(read) if matches!(self.owners(cx), Owners::Failed) => read.refresh(cx),
            None if accounts_connected(&self.records) => {
                self.owners = Some(QueryHandle::new(&self.hub, |api: ProjectsClient| api.repository_owners(), cx));
            }
            Some(_) | None => {}
        }
        cx.notify();
    }

    /// With no account to ask as, there are none.
    pub(super) fn owners<'a>(&self, cx: &'a App) -> Owners<'a> {
        let Some(read) = &self.owners else { return Owners::Read(&[]) };
        if read.is_reading(cx) {
            return Owners::Reading;
        }
        match read.read(cx).ready() {
            Some(Outcome::Response(list)) => Owners::Read(&list.owners),
            Some(Outcome::Error(_)) | None => Owners::Failed,
        }
    }

    /// `None` for a repository that stays off GitHub, and until the owners are read.
    pub(super) fn owner<'a>(&self, editor: &Editor, cx: &'a App) -> Option<&'a RepositoryOwner> {
        match self.owners(cx) {
            Owners::Read(owners) => editor.owner.found(owners),
            Owners::Reading | Owners::Failed => None,
        }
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
        if let Some(owner) = self.owner(editor, cx)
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
        if let Some(owner) = self.owner(editor, cx) {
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
        } else if editor.folder.is_none() && editor.parent.is_some() && !matches!(self.owners(cx), Owners::Reading) {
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
        if self.owner(editor, cx).is_none()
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
