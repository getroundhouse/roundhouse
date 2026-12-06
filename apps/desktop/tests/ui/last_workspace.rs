//! The app itself keeps which workspace was open last and what's saved of it, so these tests open on a fake hub.

#![cfg(test)]

use client_core::fake_hub::World;
use client_core::this_device::Preferences;
use gpui_kit::TestAppContext;
use protocol::model::{WorkspaceId, WorkspaceStatus};

use crate::support::{FakeHub, TIMEOUT, Ui, project_row, sidebar_row, two_projects_world, with_a_chat};

/// Each test app has its own memory, so the second has only what the first saved.
#[spec_link::spec("window/opening.md", "the-window-opens-on-the-workspace-that-was-selected-when-the-app-quit")]
#[spec_link::spec(
    "window/opening.md",
    "for-each-hub-the-app-remembers-on-this-mac-which-workspace-was-last-selected-as-it-remembers-where-the-window-was"
)]
#[gpui_kit::test]
fn the_window_opens_on_the_workspace_it_was_left_on_in_a_project_still_collapsed(
    first: &mut TestAppContext,
    again: &mut TestAppContext,
) {
    let (world, [project, _], [upper, lower, third, _]) = two_projects_world();
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(first, &fake);
    ui.wait("the top of the sidebar", |ui| ui.view().selected() == Some(&upper));
    for workspace in [&third, &lower] {
        ui.click(sidebar_row(workspace));
        ui.wait("the workspace", |ui| ui.view().selected() == Some(workspace));
    }
    ui.click(project_row(&project));
    ui.click("home");
    ui.wait("Home", |ui| ui.has("home-page"));
    ui.cx.update(|cx| cx.dispatch_action(&desktop::OpenSettings));
    ui.wait("Settings", |ui| ui.has("settings-back"));
    ui.quit();

    let mut ui = Ui::open_on(again, &fake);

    ui.wait("the workspace's chat", |ui| ui.transcript().is_some());
    assert_eq!(ui.view().selected(), Some(&lower));
    assert!(!ui.has("home-page") && !ui.has("settings-back"), "the workspace, rather than Home or Settings");
    assert!(!ui.has(sidebar_row(&lower)) && ui.has(sidebar_row(&third)), "its project is still collapsed");
    assert!(!ui.cx.update(|cx| cx.is_action_available(&desktop::GoBack)), "it's where the window starts");
}

/// Settings opened over Home is in `the_window_opens_on_the_workspace_it_was_left_on_in_a_project_still_collapsed`.
#[spec_link::spec("window/opening.md", "the-window-opens-on-the-workspace-that-was-selected-when-the-app-quit")]
#[gpui_kit::test]
fn a_window_left_on_home_opens_on_the_workspace_under_it(first: &mut TestAppContext, again: &mut TestAppContext) {
    let (world, _, [upper, lower, _, _]) = two_projects_world();
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(first, &fake);
    ui.wait("the top of the sidebar", |ui| ui.view().selected() == Some(&upper));
    ui.click(sidebar_row(&lower));
    ui.wait("the workspace", |ui| ui.view().selected() == Some(&lower));
    ui.click("home");
    ui.wait("Home", |ui| ui.has("home-page"));
    ui.quit();

    let mut ui = Ui::open_on(again, &fake);

    ui.wait("the workspace's chat", |ui| ui.transcript().is_some());
    assert_eq!(ui.view().selected(), Some(&lower));
    assert!(!ui.has("home-page"), "the workspace, rather than Home");
}

/// That's the top of what the sidebar shows, not of a collapsed project above it.
#[spec_link::spec("window/opening.md", "the-window-opens-on-the-workspace-that-was-selected-when-the-app-quit")]
#[gpui_kit::test]
fn a_window_left_on_a_workspace_archived_since_opens_on_the_first_of_its_project_or_else_the_top_of_the_sidebar(
    one_left: &mut TestAppContext,
    none_left: &mut TestAppContext,
) {
    let (mut world, _, [_, _, archived, last]) = two_projects_world();
    world.workspace_mut(&archived).status = WorkspaceStatus::Archived;
    let fake = left_on(&archived, world);

    opens_on(one_left, &fake, &last);

    let (mut world, [collapsed, _], [_, _, archived, last]) = two_projects_world();
    for gone in [&archived, &last] {
        world.workspace_mut(gone).status = WorkspaceStatus::Archived;
    }
    let third = world.repo("tracks");
    let below = with_a_chat(&mut world, &third, "below");
    let fake = left_on(&archived, world);
    std::fs::write(fake.settings_file(), format!(r#"{{"collapsed_projects": ["{collapsed}"]}}"#)).unwrap();

    opens_on(none_left, &fake, &below);
}

fn left_on(workspace: &WorkspaceId, world: World) -> FakeHub {
    let fake = FakeHub::holding(world);
    let mut preferences = Preferences::in_dir(&fake.source().paths.data_dir, |failure| panic!("{failure}"));
    preferences.left_on(None, Some(workspace));
    preferences.saved().recv_timeout(TIMEOUT).unwrap();
    fake
}

fn opens_on(cx: &mut TestAppContext, fake: &FakeHub, workspace: &WorkspaceId) {
    let mut ui = Ui::open_on(cx, fake);
    ui.wait("a workspace's chat", |ui| ui.transcript().is_some());
    assert_eq!(ui.view().selected(), Some(workspace));
    assert_eq!(ui.view().error, None);
}
