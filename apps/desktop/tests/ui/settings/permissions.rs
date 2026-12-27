#![cfg(test)]

use desktop::{Permission, Standing};
use gpui_kit::TestAppContext;

use super::made_up::in_a_workspace;
use super::open_settings;
use crate::support::Ui;

/// The app reads them again, as it does when its window comes in front, such as from System Settings.
fn system_says(ui: &mut Ui<'_>, standings: &[(Permission, Standing)]) {
    ui.cx.update(|cx| {
        for &(permission, standing) in standings {
            desktop::set_permission(permission, standing, cx);
        }
    });
    ui.send_to_back();
    ui.bring_to_front();
}

fn saying(ui: &mut Ui<'_>) -> [usize; 4] {
    ["Allowed", "Not asked yet", "Off", "Can't tell"].map(|said| ui.labelled(said).len())
}

fn button(id: &str) -> String {
    format!("settings-permission-{id}")
}

#[gpui_kit::test]
fn each_permission_says_how_it_stands_and_its_button_asks_or_opens_system_settings(cx: &mut TestAppContext) {
    let (_hub, mut ui) = in_a_workspace(cx);
    system_says(
        &mut ui,
        &[
            (Permission::Notifications, Standing::Allowed),
            (Permission::Microphone, Standing::NotAsked),
            (Permission::InputMonitoring, Standing::Unknown),
            (Permission::ControlOtherApps, Standing::Off),
        ],
    );
    open_settings(&mut ui);
    ui.click("settings-page-permissions");

    assert_eq!(saying(&mut ui), [1, 1, 1, 1], "each row says how the system says it stands");
    assert!(!ui.has(button("notifications")), "one that's allowed has no button");
    assert!(!ui.has(button("input-monitoring")), "nor one the system won't say of");
    assert!(!ui.has(button("background")), "what the hub needs is on its own page");

    ui.click(button("microphone"));
    assert_eq!(ui.cx.read(desktop::permissions_asked_for), [Permission::Microphone], "Allow… has the system ask");
    assert!(ui.cx.read(desktop::permissions_opened).is_empty(), "and opens nothing");

    let said = ui.label("settings-permission-control-other-apps-where").unwrap();
    assert!(said.contains("System & App Protection Override") && said.contains("choose Roundhouse under"), "{said}");
    ui.click(button("control-other-apps"));
    let opened = ui.cx.read(desktop::permissions_opened);
    assert_eq!(opened, [Permission::ControlOtherApps], "Open System Settings opens its place there");

    system_says(&mut ui, &[(Permission::ControlOtherApps, Standing::Allowed)]);
    ui.wait("coming back to the app to read it again", |ui| !ui.has(button("control-other-apps")));
    assert_eq!(saying(&mut ui), [2, 1, 0, 1]);
    assert!(!ui.has("settings-permission-control-other-apps-where"), "where to go goes once it's allowed");
}
