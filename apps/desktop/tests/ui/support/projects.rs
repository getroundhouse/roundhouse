use client_core::fake_hub::World;
use gpui_kit::{ElementId, SharedString, TestAppContext};
use protocol::model::{RepoId, SessionStatus, WorkspaceId};

use super::{FakeHub, Ui};

pub(crate) fn project_row(repo: &RepoId) -> ElementId {
    ElementId::Name(SharedString::from(format!("project-{repo}")))
}

/// Each workspace has a chat, which counts as working in it. The projects are in the order the sidebar lists them,
/// and their workspaces from the top of the sidebar down.
pub(crate) fn two_projects_world() -> (World, [RepoId; 2], [WorkspaceId; 4]) {
    let mut world = World::default();
    let repos = [world.repo("ledger"), world.repo("signals")];
    let [lower, upper] = [with_a_chat(&mut world, &repos[0], "lower"), with_a_chat(&mut world, &repos[0], "upper")];
    let [last, third] = [with_a_chat(&mut world, &repos[1], "last"), with_a_chat(&mut world, &repos[1], "third")];
    (world, repos, [upper, lower, third, last])
}

/// Made after every other in `world`.
pub(crate) fn with_a_chat(world: &mut World, repo: &RepoId, name: &str) -> WorkspaceId {
    let workspace = world.workspace(repo, name);
    world.chat(&workspace, SessionStatus::Idle, Vec::new());
    workspace
}

/// The hub goes with the test, so it's returned to be kept.
pub(crate) fn open_on_the_world(cx: &mut TestAppContext, world: World) -> (FakeHub, Ui<'_>) {
    let fake = FakeHub::holding(world);
    let ui = Ui::open_on(cx, &fake);
    (fake, ui)
}
