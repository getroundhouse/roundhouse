//! The app itself keeps which workspace was open last and what's saved of it, so these tests open on a fake hub.

#![cfg(test)]

use client_core::this_device::Preferences;
use desktop::app::HubSource;
use gpui_kit::TestAppContext;
use protocol::model::{WorkspaceId, WorkspaceStatus};
use tempfile::TempDir;
use test_hub::TestHub;

use crate::support::{TIMEOUT, Ui, direct_source, project_row, sidebar_row, two_projects_hub, with_a_chat};

/// Each test app has its own memory, so the second has only what the first saved.
#[gpui_kit::test]
fn the_window_opens_on_the_workspace_it_was_left_on_in_a_project_still_collapsed(
    first: &mut TestAppContext,
    again: &mut TestAppContext,
) {
    let (hub, [project, _], [upper, lower, third, _]) = two_projects_hub();
    let (_dir, source) = direct_source(&hub);
    let mut ui = Ui::open_on_source(first, source.clone());
    ui.wait("the top of the sidebar", |ui| ui.view().selected() == Some(&upper));
    for workspace in [&third, &lower] {
        ui.click(sidebar_row(workspace));
        ui.wait("the workspace", |ui| ui.view().selected() == Some(workspace));
    }
    ui.click(project_row(&project));
    ui.quit();

    let mut ui = Ui::open_on_source(again, source);

    ui.wait("the workspace's chat", |ui| ui.transcript().is_some());
    assert_eq!(ui.view().selected(), Some(&lower));
    assert!(!ui.has(sidebar_row(&lower)) && ui.has(sidebar_row(&third)), "its project is still collapsed");
    assert!(!ui.cx.update(|cx| cx.is_action_available(&desktop::GoBack)), "it's where the window starts");
}

/// That's the top of what the sidebar shows, not of a collapsed project above it.
#[gpui_kit::test]
fn a_window_left_on_a_workspace_archived_since_opens_on_the_first_of_its_project_or_else_the_top_of_the_sidebar(
    one_left: &mut TestAppContext,
    none_left: &mut TestAppContext,
) {
    let (hub, _, [_, _, archived, last]) = two_projects_hub();
    hub.update_workspace(&archived, |w| w.status = WorkspaceStatus::Archived);
    let (_dir, source) = left_on(&archived, &hub);

    opens_on(one_left, source, &last);

    let (hub, [collapsed, _], [_, _, archived, last]) = two_projects_hub();
    for gone in [&archived, &last] {
        hub.update_workspace(gone, |w| w.status = WorkspaceStatus::Archived);
    }
    let third = hub.project("tracks");
    let below = with_a_chat(&hub, &third, "below");
    let (_dir, source) = left_on(&archived, &hub);
    let settings = source.paths.data_dir.join("settings.json");
    std::fs::write(settings, format!(r#"{{"collapsed_projects": ["{collapsed}"]}}"#)).unwrap();

    opens_on(none_left, source, &below);
}

fn left_on(workspace: &WorkspaceId, hub: &TestHub) -> (TempDir, HubSource) {
    let (dir, source) = direct_source(hub);
    let mut preferences = Preferences::in_dir(&source.paths.data_dir, |failure| panic!("{failure}"));
    preferences.left_on(None, Some(workspace));
    preferences.saved().recv_timeout(TIMEOUT).unwrap();
    (dir, source)
}

fn opens_on(cx: &mut TestAppContext, source: HubSource, workspace: &WorkspaceId) {
    let mut ui = Ui::open_on_source(cx, source);
    ui.wait("a workspace's chat", |ui| ui.transcript().is_some());
    assert_eq!(ui.view().selected(), Some(workspace));
    assert_eq!(ui.view().error, None);
}
