use std::collections::HashMap;
use std::rc::Rc;

use client_core::Hub;
use client_core::add_project::{AddProject, Ask, Pause, PickedRepository, Stepped, Toward, Turn, accounts_connected};
use client_core::records::Snapshot;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    App, AppContext as _, Context, Entity, PathPromptOptions, ScrollStrategy, Subscription, UniformListScrollHandle,
    Window,
};
use protocol::client::github_repositories::RepositoryOwner;
use protocol::client::records::{
    AddTo, CheckProjectFolder, FolderState, ProjectFolder, ProjectProgress, RepositoryChoice,
};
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
    pub(super) remove: Vec<protocol::model::RepositoryId>,
    pub(super) hub: Hub,
    pub(super) page: Page,
    pub(super) can_create: bool,
    pub(super) owners: Option<Vec<RepositoryOwner>>,
    pub(super) repository_name: Entity<InputState>,
    pub(super) reading: usize,
    /// As the window last read them. They name the accounts that can see each repository.
    pub(super) records: Snapshot,
    pub(super) state: AddProject,
    pub(super) search: Entity<InputState>,
    pub(super) name: Entity<InputState>,
    pub(super) project: Option<ProjectId>,
    pub(super) clones: Option<CloneSettings>,
    pub(super) hovered_folder: Option<String>,
    pub(super) folders: HashMap<String, ProjectFolder>,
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
                    Self::wait_out(pause, cx);
                }
            }
        });
        let naming = cx.subscribe(&repository_name, |_, _, _: &InputEvent, cx| cx.notify());
        let typing = cx.subscribe(&name, |_, _, _: &InputEvent, cx| cx.notify());
        let Opened { local, project, connect } = opened;
        let clones = local.then(|| records.hub_settings().and_then(|s| s.clones.clone()).unwrap_or_default());
        let (state, first) = AddProject::open(accounts_connected(&records));
        let scroll = UniformListScrollHandle::new();
        let adding = Self {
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
            can_create: false,
            owners: None,
            repository_name,
            reading: 0,
            _typing: [searching, typing, naming],
        };
        if local {
            adding.check_support(cx);
        }
        if let Some(first) = first {
            adding.ask(first, cx);
        }
        adding
    }

    fn wait_out(Pause { turn, wait }: Pause, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |this, cx| this.pause_ended(turn, cx));
        })
        .detach();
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

    fn ask(&self, ask: Ask, cx: &mut Context<Self>) {
        let reply = self.hub.ask(ask.request.clone());
        cx.spawn(async move |this, cx| {
            let read = reply.recv().await;
            let _ = this.update(cx, |this, cx| {
                this.state.read(&ask, read);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn toggle(&mut self, row: PickedRepository, window: &mut Window, cx: &mut Context<Self>) {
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
            self.read_folder(path.clone(), cx);
            let choice = RepositoryChoice::Folder { path };
            self.toggle(PickedRepository { name, choice }, window, cx);
        }
    }

    fn read_folder(&mut self, path: String, cx: &mut Context<Self>) {
        self.folders.remove(&path);
        self.reading += 1;
        let reply = self.hub.ask(CheckProjectFolder { path: path.clone() });
        cx.spawn(async move |this, cx| {
            let read = reply.recv().await;
            let _ = this.update(cx, |this, cx| {
                this.reading -= 1;
                if let Ok(folder) = read {
                    if folder.state == Some(FolderState::OutsideGit)
                        && let Some(index) = this
                            .state
                            .selected()
                            .iter()
                            .position(|r| matches!(&r.choice, RepositoryChoice::Folder{path:p} if *p==path))
                    {
                        let name = this.state.selected()[index].name.clone();
                        let choice = RepositoryChoice::SetUpFolder {
                            path: path.clone(),
                            initialize: true,
                            repository: None,
                            github: None,
                        };
                        this.state.replace(index, PickedRepository { name, choice });
                    }
                    this.folders.insert(path, folder);
                }
                cx.notify();
            });
        })
        .detach();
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
            drop(self.hub.ask(ProjectProgress { client_request_id: id.clone(), cancel: true }));
        }
    }

    pub(super) fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.reading > 0 {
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
        let Some(request) = self.state.add(project, self.clones.clone()) else { return };
        let editing = matches!(request.project, AddTo::Edit { force: false, .. });
        cx.notify();
        let id = request.client_request_id.clone();
        let reply = self.hub.ask(request);
        let hub = self.hub.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                if !this.update(cx, |this, _| this.state.running() == Some(&id)).unwrap_or(false) {
                    break;
                }
                let asked = ProjectProgress { client_request_id: id.clone(), cancel: false };
                let Ok(progress) = hub.ask(asked).recv().await else { break };
                let _ = this.update(cx, |this, cx| {
                    this.state.progress(progress);
                    cx.notify();
                });
            }
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            let added = reply.recv().await;
            let _ = this.update_in(cx, |this, window, cx| {
                let force = editing && added.as_ref().is_err_and(|e| e.would_lose().is_some());
                if this.state.added(added).is_some() {
                    look::close_dialog(window, cx);
                } else if force {
                    this.confirm_edits(true, window, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}
