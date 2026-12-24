use std::collections::HashMap;
use std::rc::Rc;

use client_core::add_project::{AddProject, Ask, Pause, PickedRepository, Stepped, Toward, Turn, accounts_connected};
use client_core::records::Snapshot;
use client_core::{ClientError, Hub};
use client_ui::{CommandHandle, QueryHandle, SubscriptionHandle};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    App, AppContext as _, Context, Entity, PathPromptOptions, ScrollStrategy, Subscription, Task,
    UniformListScrollHandle, Window,
};
use protocol::client::Outcome;
use protocol::client::github_repositories::RepositoryOwners;
use protocol::client::projects::{ProjectProgress, ProjectsClient};
use protocol::client::records::{AddTo, FolderState, ProjectFolder, RepositoryChoice};
use protocol::model::{CloneSettings, ProjectId};

use super::creation::Page;
use super::drawn;

const SEARCH: &str = "Search your repositories on GitHub";
pub(crate) type InPlace = Rc<dyn Fn(&mut Window, &mut App)>;

pub(crate) struct Opened {
    pub(crate) local: bool,
    pub(crate) project: Option<ProjectId>,
    pub(crate) connect: InPlace,
}

pub(crate) struct Adding {
    /// Waits for a pause in the typing, or for the next page of repositories, which joins the pages before it.
    listing: Option<Task<()>>,
    pub(super) remove: Vec<protocol::model::RepositoryId>,
    pub(super) hub: Hub,
    pub(super) page: Page,
    /// Read once the first new repository is started, with an account to ask as.
    pub(super) owners: Option<QueryHandle<Outcome<RepositoryOwners>>>,
    pub(super) repository_name: Entity<InputState>,
    command: CommandHandle,
    pub(super) progress: Option<SubscriptionHandle<ProjectProgress>>,
    /// As the window last read them. They name the accounts that can see each repository.
    pub(super) records: Snapshot,
    pub(super) state: AddProject,
    pub(super) search: Entity<InputState>,
    pub(super) name: Entity<InputState>,
    pub(super) project: Option<ProjectId>,
    /// Only on this machine's hub, which is also the only one to take a folder or make a repository.
    pub(super) clones: Option<CloneSettings>,
    pub(super) hovered_folder: Option<String>,
    /// What the hub finds in each folder picked, by the path it was picked at.
    pub(super) folders: HashMap<String, QueryHandle<Outcome<ProjectFolder>>>,
    pub(super) pictures: super::pictures::Pictures,
    pub(super) connect: InPlace,
    /// Moving the pick with the keys keeps the picked row in sight of it.
    pub(super) scroll: UniformListScrollHandle,
    _typing: [Subscription; 3],
}

/// Returns the dialog, which the window tells of the records as they change.
pub(crate) fn open(hub: Hub, records: Snapshot, opened: Opened, window: &mut Window, cx: &mut App) -> Entity<Adding> {
    let search = cx.new(|cx| InputState::new(window, cx).placeholder(SEARCH));
    let name = cx.new(|cx| InputState::new(window, cx).placeholder("Project name"));
    let repository = cx.new(|cx| InputState::new(window, cx).placeholder("Repository name"));
    let fields = (search.clone(), name, repository);
    let adding = cx.new(|cx| Adding::new(hub, records, opened, fields, cx));
    let drawn = adding.clone();
    look::open_dialog(window, cx, move |_, cx| drawn::dialog(&drawn, cx));
    // After opening, which focuses the dialog itself.
    search.update(cx, |search, cx| search.focus(window, cx));
    adding
}

impl Adding {
    /// Takes the window's newest records, so an account's name GitHub gave since the dialog opened shows.
    pub(crate) fn take_records(&mut self, records: Snapshot, cx: &mut Context<Self>) {
        self.remove.retain(|id| records.repository(id).is_some_and(|repo| !repo.detached));
        self.records = records;
        cx.notify();
    }
}

impl Adding {
    fn new(
        hub: Hub,
        records: Snapshot,
        opened: Opened,
        (search, name, repository_name): (Entity<InputState>, Entity<InputState>, Entity<InputState>),
        cx: &mut Context<Self>,
    ) -> Self {
        let searching = cx.subscribe(&search, |this, search, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let typed = search.read(cx).value().to_string();
                if let Some(pause) = this.state.search_typed(&typed) {
                    this.wait_out(pause, cx);
                }
            }
        });
        let naming = cx.subscribe(&repository_name, |_, _, _: &InputEvent, cx| cx.notify());
        let typing = cx.subscribe(&name, |_, _, _: &InputEvent, cx| cx.notify());
        let Opened { local, project, connect } = opened;
        let clones = local.then(|| records.hub_settings().and_then(|s| s.clones.clone()).unwrap_or_default());
        let (state, first) = AddProject::open(accounts_connected(&records));
        let scroll = UniformListScrollHandle::new();
        let mut adding = Self {
            listing: None,
            remove: Vec::new(),
            hub,
            records,
            state,
            search,
            name,
            project,
            clones,
            hovered_folder: None,
            folders: HashMap::new(),
            pictures: super::pictures::Pictures::default(),
            connect,
            scroll,
            page: Page::Main,
            owners: None,
            repository_name,
            command: CommandHandle::new(cx),
            progress: None,
            _typing: [searching, typing, naming],
        };
        if let Some(first) = first {
            adding.ask(first, cx);
        }
        adding
    }

    fn wait_out(&mut self, Pause { turn, wait }: Pause, cx: &mut Context<Self>) {
        self.listing = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |this, cx| this.pause_ended(turn, cx));
        }));
    }

    fn pause_ended(&mut self, turn: Turn, cx: &mut Context<Self>) {
        if let Some(ask) = self.state.pause_ended(turn) {
            self.ask(ask, cx);
        }
    }

    pub(super) fn more(&mut self, cx: &mut Context<Self>) {
        if let Some(ask) = self.state.more() {
            self.ask(ask, cx);
        }
    }

    pub(super) fn try_again(&mut self, cx: &mut Context<Self>) {
        if let Some(ask) = self.state.try_again() {
            self.ask(ask, cx);
            cx.notify();
        }
    }

    fn ask(&mut self, ask: Ask, cx: &mut Context<Self>) {
        let reply = self.hub.send(|api: ProjectsClient| api.github_repositories(ask.request.clone()));
        self.listing = Some(cx.spawn(async move |this, cx| {
            let read = reply.await.map_err(ClientError::from).and_then(|page| page.into_result().map_err(Into::into));
            let _ = this.update(cx, |this, cx| {
                this.state.read(&ask, read);
                cx.notify();
            });
        }));
    }

    pub(super) fn toggle(&mut self, row: PickedRepository, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = row.choice.folder()
            && self.state.selected().iter().any(|r| r.choice == row.choice)
        {
            self.folders.remove(path);
        }
        self.state.toggle(row);
        self.suggest(window, cx);
    }

    pub(super) fn suggest(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let suggested = self.state.suggested_name();
        let placeholder = if suggested.is_empty() { "Project name" } else { suggested };
        self.name.update(cx, |field, cx| field.set_placeholder(placeholder.to_owned(), window, cx));
        cx.notify();
    }

    pub(super) fn pick_folder(&mut self, parent: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.clones.is_none() || self.state.adding() {
            return;
        }
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: !parent,
            prompt: Some(if parent { "Choose" } else { "Add" }.into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                for path in paths {
                    if parent {
                        let path = path.to_string_lossy().into_owned();
                        if let Page::New(editor) = &mut this.page {
                            editor.parent = Some(path);
                        } else {
                            this.clones = Some(CloneSettings { managed: false, folder: Some(path) });
                        }
                        cx.notify();
                        break;
                    }
                    this.picked_folder(&path, window, cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn picked_folder(&mut self, path: &std::path::Path, window: &mut Window, cx: &mut Context<Self>) {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let path = path.to_string_lossy().into_owned();
        if !self.state.selected().iter().any(|r| r.choice.folder() == Some(&path)) {
            let checking = path.clone();
            let read = QueryHandle::new(&self.hub, move |api: ProjectsClient| api.check_folder(checking.clone()), cx);
            self.folders.insert(path.clone(), read);
            let choice = RepositoryChoice::Folder { path };
            self.toggle(PickedRepository { name, choice }, window, cx);
        }
    }

    /// `None` until it's checked, or if it couldn't be. It can still be added.
    pub(super) fn folder<'a>(&self, path: &str, cx: &'a App) -> Option<&'a ProjectFolder> {
        match self.folders.get(path)?.read(cx).ready()? {
            Outcome::Response(folder) => Some(folder),
            Outcome::Error(_) => None,
        }
    }

    pub(super) fn checking(&self, cx: &App) -> bool {
        self.folders.values().any(|folder| folder.is_reading(cx))
    }

    pub(super) fn is_outside_git(&self, path: &str, cx: &App) -> bool {
        self.folder(path, cx).is_some_and(|folder| folder.state == Some(FolderState::OutsideGit))
    }

    /// Only a folder the hub said is outside Git has Git set up in it. One it couldn't check is sent as it is.
    fn set_up_plain_folders(&mut self, cx: &App) {
        let plain = self.state.selected().iter().enumerate().filter_map(|(index, row)| {
            let RepositoryChoice::Folder { path } = &row.choice else { return None };
            self.is_outside_git(path, cx).then(|| {
                let path = path.clone();
                let choice = RepositoryChoice::SetUpFolder { path, initialize: true, repository: None, github: None };
                (index, PickedRepository { name: row.name.clone(), choice })
            })
        });
        for (index, row) in plain.collect::<Vec<_>>() {
            self.state.replace(index, row);
        }
    }

    pub(super) fn step(&mut self, toward: Toward, cx: &mut Context<Self>) -> bool {
        let existing = self.project.iter().flat_map(|id| self.records.repositories(id)).collect::<Vec<_>>();
        let in_project =
            |id: &protocol::model::GithubRepositoryId| existing.iter().any(|r| r.link.github() == Some(id));
        let Some(Stepped { at, more }) = self.state.step(toward, in_project) else { return false };
        let offset = if self.page.choosing() { 0 } else { self.existing().count() + self.state.selected().len() };
        self.scroll.scroll_to_item(offset + at, ScrollStrategy::Nearest);
        if let Some(more) = more {
            self.ask(more, cx);
        }
        cx.notify();
        true
    }

    pub(super) fn cancel(&self) {
        if let Some(id) = self.state.running() {
            drop(self.hub.send(|api: ProjectsClient| api.cancel_add(id.clone())));
        }
    }

    pub(super) fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.checking(cx) {
            return;
        }
        if !self.remove.is_empty() {
            self.confirm_edits(false, window, cx);
            return;
        }
        if self.state.selected().is_empty()
            && let Some(seen) = self.state.listed().repositories().iter().find(|r| Some(&r.id) == self.state.chosen())
        {
            self.state.toggle(PickedRepository {
                choice: RepositoryChoice::Github { id: seen.id.clone() },
                name: seen.repository.to_string(),
            });
        }
        let project = if let Some(id) = &self.project {
            AddTo::Existing { id: id.clone() }
        } else {
            let typed = self.name.read(cx).value();
            let name = if typed.trim().is_empty() { self.state.suggested_name() } else { typed.trim() };
            AddTo::New { name: name.to_owned() }
        };
        self.send(project, window, cx);
    }

    pub(super) fn send(&mut self, project: AddTo, window: &mut Window, cx: &mut Context<Self>) {
        self.set_up_plain_folders(cx);
        let Some(request) = self.state.add(project, self.clones.clone()) else { return };
        let can_force = matches!(request.project, AddTo::Edit { force: false, .. });
        let id = request.client_request_id.clone();
        let (view, window) = (cx.weak_entity(), window.window_handle());
        self.command.start_outcome(
            || self.hub.send(|api: ProjectsClient| api.add(request)),
            move |added, cx| {
                let _ = window.update(cx, |_, window, cx| {
                    view.update(cx, |this, cx| {
                        this.progress = None;
                        let force = can_force && added.as_ref().is_err_and(|e| e.would_lose().is_some());
                        if this.state.added(added).is_some() {
                            look::close_dialog(window, cx);
                        } else if force {
                            this.confirm_edits(true, window, cx);
                        } else {
                            // It may have got as far as setting Git up in them.
                            this.folders.values().for_each(|folder| folder.refresh(cx));
                        }
                        cx.notify();
                    })
                });
            },
            cx,
        );
        self.progress =
            Some(SubscriptionHandle::new(&self.hub, move |api: ProjectsClient| api.progress(id.clone()), cx));
        cx.notify();
    }
}
