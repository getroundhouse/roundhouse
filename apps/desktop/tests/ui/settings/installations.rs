#![cfg(test)]

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, TestAppContext};
use protocol::client::machines::{LocalInstallation, MachineInfo, SaveFailure, SaveResult};
use protocol::model::{AgentKind, CliSource};
use test_hub::TestHub;

use super::agents::to_agents;
use crate::support::{Ui, labelled};

const CHOOSE: &str = "Machines.choose_local_cli";
const SYSTEM: &str = "System, /tools/claude";

fn machine(name: &str, source: CliSource, path: Option<&str>) -> MachineInfo {
    MachineInfo {
        hub: "studio".into(),
        name: name.into(),
        installations: vec![LocalInstallation { agent: AgentKind::Claude, source, path: path.map(str::to_owned) }],
        logins: vec![],
    }
}

fn installations<'a>(cx: &'a mut TestAppContext, hub: &TestHub) -> Ui<'a> {
    hub.wire().respond_seven("Machines.info", machine("Studio", CliSource::Managed, Some("/tools/claude")));
    let mut ui = Ui::open_on(cx, hub);
    to_agents(&mut ui);
    ui.wait("local installation", |ui| ui.on("local-installation"));
    ui.click("local-installation");
    ui.wait("the local CLI", |ui| ui.on("cli-claude"));
    ui
}

#[gpui_kit::test]
fn choosing_a_cli_reads_the_new_machine_information_after_saving(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let refreshed = hub.wire().hold_seven_replies("Machines.info", machine("Maple", CliSource::System, None));
    refreshed.let_go();
    let mut ui = installations(cx, &hub);
    let reads = hub.asked().count("Machines.info");
    refreshed.hold();
    ui.pick_item("cli-claude", SYSTEM);
    ui.wait("the read after saving", |_| refreshed.held() == 1);
    assert!(ui.label("cli-claude").unwrap().ends_with(", Managed"));
    refreshed.let_go();
    ui.wait("the saved choice", |ui| ui.label("cli-claude").is_some_and(|label| label.ends_with(", System")));
    ui.click("cli-claude");
    assert!(!ui.labelled("System, Not found on Maple").is_empty());
    assert_eq!(hub.asked().count(CHOOSE), 1);
    assert_eq!(hub.asked().count("Machines.info"), reads + 1);
}

#[gpui_kit::test]
fn a_refused_choice_leaves_the_installation_available(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    hub.wire().respond_seven(CHOOSE, SaveResult::Err(SaveFailure::Invalid("Unknown CLI source.".into())));
    let mut ui = installations(cx, &hub);
    let reads = hub.asked().count("Machines.info");
    ui.pick_item("cli-claude", SYSTEM);
    ui.wait("the hub's refusal", |ui| ui.has("machine-error"));
    assert_eq!(hub.asked().count("Machines.info"), reads);
    assert!(ui.on("cli-claude"));
    assert!(ui.label("cli-claude").unwrap().ends_with(", Managed"));
}

#[gpui_kit::test]
fn a_cli_choice_finished_after_reconnecting_refreshes_the_current_machine(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let mut ui = installations(cx, &hub);
    let held = hub.wire().hold_seven_replies(CHOOSE, SaveResult::Ok(()));
    let reads = hub.asked().count("Machines.info");
    ui.pick_item("cli-claude", SYSTEM);
    ui.wait("the old connection's choice", |ui| held.held() == 1 && ui.off("cli-claude"));

    let next = hub.connector_with_seven()(&"desktop".into()).unwrap();
    ui.view().hub().carry_on_to(&next);
    ui.redraw();
    ui.wait("the new connection's snapshot", |ui| hub.asked().count("Machines.info") > reads && ui.off("cli-claude"));
    let reads = hub.asked().count("Machines.info");
    held.let_go();
    ui.wait("the read after saving", |ui| hub.asked().count("Machines.info") > reads && ui.on("cli-claude"));
    assert!(ui.label("cli-claude").unwrap().ends_with(", Managed"));
    assert_eq!(hub.asked().count(CHOOSE), 1);
}

#[gpui_kit::test]
fn a_cli_menu_opened_before_reconnecting_chooses_on_the_new_connection(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let mut ui = installations(cx, &hub);
    let linked = ui.view().hub().clone();
    let next = hub.connector_with_seven()(&"desktop".into()).unwrap();
    let reads = hub.asked().count("Machines.info");
    let held = hub.wire().hold_seven_replies(CHOOSE, SaveResult::Ok(()));
    ui.click("cli-claude");

    // The new connection is ready before the window has drawn its first frame on it.
    ui.cx
        .update_window(ui.handle, |_, window, cx| {
            let item = labelled(window, SYSTEM);
            linked.carry_on_to(&next);
            window.between_frames().click(item, cx);
        })
        .unwrap();

    ui.wait("the choice on the new connection", |ui| {
        held.held() == 1 && ui.off("cli-claude") && hub.asked().count("Machines.info") > reads
    });
    let reads = hub.asked().count("Machines.info");
    held.let_go();
    ui.wait("the read after saving", |ui| hub.asked().count("Machines.info") > reads && ui.on("cli-claude"));
    assert_eq!(hub.asked().count(CHOOSE), 1);
}
