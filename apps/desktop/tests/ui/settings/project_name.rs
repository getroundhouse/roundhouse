#![cfg(test)]
use gpui_kit::TestAppContext;
use protocol::client::projects::RenameOutcome;
use test_hub::TestHub;

use super::open_settings;
use crate::support::Ui;

#[gpui_kit::test]
fn a_refused_project_name_says_so_and_can_be_tried_again(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let id = hub.project("notes");
    let method = "Projects.rename";
    hub.wire().respond_seven(method, RenameOutcome::ProjectMissing);
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click(format!("settings-page-project-{id}"));
    ui.click("project-name");
    ui.press("secondary-a");
    ui.input("Site");

    for tried in 1..=2 {
        ui.click("save-project-name");
        ui.wait("the hub to be asked", |_| hub.asked().count(method) == tried);
        ui.wait("the refusal", |ui| ui.has("project-name-refused"));
    }
    assert_eq!(ui.view().records().projects()[0].name, "notes");
}
