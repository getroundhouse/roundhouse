//! Projects as the tests find them: a world with two, each with workspaces, on a fake hub, and a project's row in
//! the sidebar.

use client_core::fake_hub::World;
use gpui_kit::{ElementId, SharedString, TestAppContext};
use protocol::model::{RepoId, SessionStatus, WorkspaceId};

use super::{FakeHub, Ui};

/// A project's row in the sidebar.
pub(crate) fn project_row(repo: &RepoId) -> ElementId {
    ElementId::Name(SharedString::from(format!("project-{repo}")))
}

/// A world with two projects, each with two workspaces, for a fake hub. Each workspace has a chat, made with it,
/// which counts as working in it, so each is the one last worked in when it's made, as a new one is. The projects are
/// returned in the order the sidebar lists them (by name), and their workspaces from the top of the sidebar down.
pub(crate) fn two_projects_world() -> (World, [RepoId; 2], [WorkspaceId; 4]) {
    let mut world = World::default();
    let repos = [world.repo("ledger"), world.repo("signals")];
    let [lower, upper] = [with_a_chat(&mut world, &repos[0], "lower"), with_a_chat(&mut world, &repos[0], "upper")];
    let [last, third] = [with_a_chat(&mut world, &repos[1], "last"), with_a_chat(&mut world, &repos[1], "third")];
    (world, repos, [upper, lower, third, last])
}

/// A workspace in `repo`, made after every other in `world`, with a chat that's had nothing said in it yet.
pub(crate) fn with_a_chat(world: &mut World, repo: &RepoId, name: &str) -> WorkspaceId {
    let workspace = world.workspace(repo, name);
    world.chat(&workspace, SessionStatus::Idle, Vec::new());
    workspace
}

/// The window, open on a fake hub holding `world`. The hub goes with the test, so it's returned to be kept.
pub(crate) fn open_on_the_world(cx: &mut TestAppContext, world: World) -> (FakeHub, Ui<'_>) {
    let fake = FakeHub::holding(world);
    let ui = Ui::open_on(cx, &fake);
    (fake, ui)
}
