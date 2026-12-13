//! What Back and Forward come to is `app::selection`'s rule, which its unit tests pin, so this shows that the keys
//! reach it.

#![cfg(test)]

use gpui_kit::{Action, TestAppContext};
use protocol::model::{WorkspaceId, WorkspaceStatus};
use test_hub::{NOW_MS, TestHub};

use crate::support::{Ui, archive_elsewhere, sidebar_row, with_a_chat};

/// Whether `action` is offered, which is whether anything where focus is takes it.
fn offered(ui: &mut Ui<'_>, action: &dyn Action) -> bool {
    ui.frame();
    ui.cx.update(|cx| cx.is_action_available(action))
}

fn press_to(ui: &mut Ui<'_>, key: &str, workspace: &WorkspaceId) {
    ui.press(key);
    ui.wait(key, |ui| ui.view().selected() == Some(workspace) && !ui.has("home-page"));
}

fn show_home(ui: &mut Ui<'_>) {
    ui.click("home");
    ui.wait("Home", |ui| ui.has("home-page"));
}

#[gpui_kit::test]
fn back_and_forward_go_through_the_workspaces_shown_in_the_order_they_were(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let [first, second, third] = ["first", "second", "third"].map(|name| with_a_chat(&hub, &project, name));
    hub.update_workspace(&first, |w| w.user_active_at_ms = Some(NOW_MS));
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the first workspace", |ui| ui.view().selected() == Some(&first) && ui.pane().is_some());
    ui.click(sidebar_row(&second));
    ui.wait("the second", |ui| ui.view().selected() == Some(&second));
    ui.click(sidebar_row(&third));
    ui.wait("the third", |ui| ui.view().selected() == Some(&third));
    assert!(!offered(&mut ui, &desktop::GoForward), "nowhere to go forward to yet");

    press_to(&mut ui, "secondary-[", &second);
    press_to(&mut ui, "secondary-[", &first);
    assert!(!offered(&mut ui, &desktop::GoBack), "the first is where it started");
    press_to(&mut ui, "secondary-]", &second);
    show_home(&mut ui);
    press_to(&mut ui, "secondary-[", &second);
    assert!(offered(&mut ui, &desktop::GoForward), "Back from Home comes back to what it covered, and no further");
    show_home(&mut ui);
    press_to(&mut ui, "secondary-]", &third);
    press_to(&mut ui, "secondary-[", &second);

    ui.click(sidebar_row(&first));
    ui.wait("the first", |ui| ui.view().selected() == Some(&first));
    assert!(!offered(&mut ui, &desktop::GoForward), "choosing one forgets what Back came back from");
    assert!(offered(&mut ui, &desktop::GoBack), "and Back comes back to the second");

    archive_elsewhere(&hub, &second);
    ui.wait("the second to be archived", |ui| {
        ui.view().records().workspaces().iter().any(|w| w.id == second && w.status == WorkspaceStatus::Archived)
    });
    assert!(!offered(&mut ui, &desktop::GoBack), "past the second, archived, is the first, which shows");
}
