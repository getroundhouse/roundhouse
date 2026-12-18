use std::collections::HashMap;

use client_core::add_project::{AddProject, PickedRepository};
use protocol::client::github_repositories::GithubRepositories;
use protocol::client::records::{AddTo, FolderState, ProjectAddition, ProjectFolder, RepositoryChoice, RepositoryStep};
use test_hub::TestHub;

use super::common::SELECT;
use super::{Frame, Screen, Step, worlds};

const OPEN: Step = Step::Click("add-project");
const NEW: Step = Step::WaitFor("add-project-new");
const READY: Step = Step::WaitFor("github-repository-R_signals");
const TICK: Step = Step::Click("github-repository-R_signals");
const PLACE: Step = Step::Click("add-project-clones");
const CREATE: Step = Step::Click("add-project-new");
const OWNER: Step = Step::Click("add-project-new-owner");
const LOCAL: Step = Step::ClickItem("Not on GitHub");
const VISIBILITY: Step = Step::WaitFor("add-project-new-visibility");
const NAME: Step = Step::Type("field-notes");
const AWAY: Step = Step::MoveAway;

const fn dialog(name: &'static str, hub: fn() -> TestHub, steps: &'static [Step]) -> Screen {
    Screen { name, hub: Some(hub), frame: Frame::Dialog, steps }
}

const fn add(name: &'static str, steps: &'static [Step]) -> Screen {
    dialog(name, worlds::repositories_seen, steps)
}

pub(super) const EXAMPLES: &[Screen] = &[
    add("add-project-open", &[SELECT, OPEN, NEW, READY, AWAY]),
    add("add-project-mixed", &[SELECT, OPEN, NEW, READY, REMEMBERED, Step::Project(mixed), AWAY]),
    add(
        "add-project-location",
        &[SELECT, OPEN, NEW, READY, REMEMBERED, Step::Project(mixed), Step::RestPointer("project-folder-1")],
    ),
    add(
        "add-project-remove",
        &[SELECT, OPEN, NEW, READY, REMEMBERED, Step::Project(mixed), Step::Point("project-folder-1")],
    ),
    add(
        "add-project-change",
        &[SELECT, OPEN, NEW, READY, REMEMBERED, Step::Project(mixed), Step::Point("project-new-0")],
    ),
    add(
        "add-project-edit",
        &[
            SELECT,
            OPEN,
            NEW,
            READY,
            REMEMBERED,
            Step::Project(mixed),
            Step::Point("project-new-0"),
            Step::Click("edit-project-repository-0"),
            AWAY,
        ],
    ),
    add("add-project-clones", &[SELECT, OPEN, NEW, READY, TICK, PLACE]),
    add("add-project-parent", &[SELECT, OPEN, NEW, READY, PARENT, Step::Project(mixed), PLACE]),
    add("add-project-own", &[SELECT, OPEN, NEW, READY, Step::Project(own), AWAY]),
    add("add-project-own-two", &[SELECT, OPEN, NEW, READY, Step::Project(two), AWAY]),
    add("add-project-long", &[SELECT, OPEN, NEW, READY, Step::Project(long), AWAY]),
    add(
        "add-project-more",
        &[SELECT, OPEN, NEW, READY, Step::Project(more), Step::ScrollToTheEnd("add-project-list"), AWAY],
    ),
    add(
        "add-project-more-failed",
        &[SELECT, OPEN, NEW, READY, Step::Project(more_failed), Step::ScrollToTheEnd("add-project-list"), AWAY],
    ),
    add(
        "add-project-search",
        &[
            SELECT,
            OPEN,
            NEW,
            READY,
            TICK,
            Step::Click("add-project-search"),
            Step::Type("ledger"),
            Step::WaitOutTyping,
            Step::WaitFor("github-repository-R_ledger"),
            AWAY,
        ],
    ),
    add("add-project-working", &[SELECT, OPEN, NEW, READY, PARENT, Step::Project(working), AWAY]),
    add("add-project-two-failures", &[SELECT, OPEN, NEW, READY, PARENT, Step::Project(failed), AWAY]),
    add(
        "add-project-failure-reason",
        &[SELECT, OPEN, NEW, READY, PARENT, Step::Project(failed), Step::RestPointer("github-repository-R_signals")],
    ),
    add("new-repository-owner", &[SELECT, OPEN, NEW, READY, CREATE, VISIBILITY, NAME, OWNER]),
    add(
        "new-repository-visibility",
        &[SELECT, OPEN, NEW, READY, CREATE, VISIBILITY, NAME, Step::Click("add-project-new-visibility")],
    ),
    add("new-repository-unplaced", &[SELECT, OPEN, NEW, READY, CREATE, VISIBILITY, NAME, OWNER, LOCAL, AWAY]),
    add(
        "new-repository-remembered",
        &[SELECT, OPEN, NEW, READY, REMEMBERED, CREATE, VISIBILITY, NAME, OWNER, LOCAL, AWAY],
    ),
    add(
        "new-repository-local-parent",
        &[SELECT, OPEN, NEW, READY, PARENT, CREATE, VISIBILITY, NAME, OWNER, LOCAL, AWAY],
    ),
    add("new-repository-parent", &[SELECT, OPEN, NEW, READY, PARENT, CREATE, VISIBILITY, NAME, AWAY]),
    dialog("add-project-unlinked", worlds::separate_files, &[SELECT, OPEN, NEW, READY, Step::Project(own), AWAY]),
    dialog(
        "add-project-unlinked-reason",
        worlds::separate_files,
        &[SELECT, OPEN, NEW, READY, Step::Project(own), Step::RestPointer("project-folder-0")],
    ),
    dialog(
        "new-repository-unlinked",
        worlds::separate_files,
        &[SELECT, OPEN, NEW, READY, REMEMBERED, CREATE, VISIBILITY, NAME, OWNER, LOCAL, AWAY],
    ),
    Screen {
        name: "settings-project-one",
        hub: Some(worlds::repositories_seen),
        frame: Frame::Layout,
        steps: &[
            SELECT,
            Step::OpenSettings,
            Step::Click("settings-page-project-repo-1"),
            Step::Click("project-repositories"),
        ],
    },
    Screen {
        name: "conversation-several",
        hub: Some(worlds::several_repositories),
        frame: Frame::Layout,
        steps: &[SELECT],
    },
];

const PARENT: Step = Step::CloneFolder { managed: false, path: "/Users/ada/Projects" };
const REMEMBERED: Step = Step::CloneFolder { managed: true, path: "/Users/ada/Projects" };

type Folders = HashMap<String, ProjectFolder>;

fn folder(state: &mut AddProject, folders: &mut Folders, name: &str, linked: bool) {
    let path = format!("/Users/ada/{name}");
    let github = linked.then(|| protocol::model::GithubRepositoryName::named("ada/notes"));
    folders.insert(
        path.clone(),
        ProjectFolder { path: path.clone(), has_address: linked, state: Some(FolderState::HasCommits), github },
    );
    state.toggle(PickedRepository { name: name.into(), choice: RepositoryChoice::Folder { path } });
}

fn own(state: &mut AddProject, folders: &mut Folders) {
    folder(state, folders, "dotfiles", false);
}

fn two(state: &mut AddProject, folders: &mut Folders) {
    own(state, folders);
    folder(state, folders, "notes", true);
}

fn mixed(state: &mut AddProject, folders: &mut Folders) {
    let name = "field-notes".to_owned();
    state.toggle(PickedRepository { name: name.clone(), choice: RepositoryChoice::NewLocal { name } });
    own(state, folders);
    state.toggle(PickedRepository {
        name: "northwind/signals".into(),
        choice: RepositoryChoice::Github { id: "R_signals".into() },
    });
}

fn working(state: &mut AddProject, folders: &mut Folders) {
    mixed(state, folders);
    state.add(
        AddTo::New { name: state.suggested_name().to_owned() },
        Some(protocol::model::CloneSettings { managed: false, folder: Some("/Users/ada/Projects".into()) }),
    );
    state.progress(ProjectAddition {
        steps: vec![RepositoryStep::Ready, RepositoryStep::Ready, RepositoryStep::Cloning],
        ..Default::default()
    });
}

fn failed(state: &mut AddProject, folders: &mut Folders) {
    working(state, folders);
    let failure = |s: &str| RepositoryStep::Failed { message: s.into() };
    state.added(Ok(ProjectAddition {
        steps: vec![
            failure("A folder named field-notes already exists."),
            RepositoryStep::Ready,
            failure("Couldn’t clone northwind/signals. Check your GitHub access."),
        ],
        ..Default::default()
    }));
}

#[expect(clippy::unwrap_used, reason = "the scene starts with a page of repositories")]
fn list(state: &mut AddProject, next: bool) {
    let first = state.listed().repositories()[0].clone();
    let repositories = (1..=16)
        .map(|i| {
            let id = format!("R_line_{i}").into();
            let repository = protocol::model::GithubRepositoryName::new("northwind", &format!("line-{i}")).unwrap();
            protocol::client::github_repositories::GithubRepositorySeen { id, repository, ..first.clone() }
        })
        .collect();
    let (mut fresh, ask) = AddProject::open(true);
    fresh.read(&ask.unwrap(), Ok(GithubRepositories { repositories, after: next.then(|| "more".into()) }));
    *state = fresh;
}

fn long(state: &mut AddProject, _: &mut Folders) {
    list(state, false);
}
fn more(state: &mut AddProject, _: &mut Folders) {
    list(state, true);
    state.more();
}
fn more_failed(state: &mut AddProject, _: &mut Folders) {
    list(state, true);
    if let Some(ask) = state.more() {
        state.read(&ask, Err(client_core::ClientError::Disconnected));
    }
}
