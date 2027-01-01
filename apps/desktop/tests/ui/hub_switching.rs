#![cfg(test)]

use std::path::Path;
use std::time::Duration;

use client_dial::PairedHub;
use desktop::last_input::last_input_was;
use desktop_scenes::support::MENU;
use gpui_kit::{TestAppContext, point, px};
use protocol::client::ClientRequest;
use test_hub::{TestHub, Turn};

use crate::menus::choose;
use crate::support::{Ui, direct_source, one_chat};

const THIS_MACHINE: &str = if cfg!(target_os = "macos") { "This Mac" } else { "This computer" };
const STUDIO: &str = "Studio";

/// With no address to dial, each hub shows in the switcher without connecting to anything.
pub(crate) fn save_hubs(data_dir: &Path, names: &[&str]) {
    let hubs: Vec<_> = names
        .iter()
        .enumerate()
        .map(|(index, name)| PairedHub {
            hub_name: (*name).into(),
            hub_key: format!("{:02x}", index + 1).repeat(32).into(),
            relay: None,
            direct: Vec::new(),
        })
        .collect();
    let settings = serde_json::json!({ "hubs": hubs });
    std::fs::write(data_dir.join("settings.json"), serde_json::to_vec(&settings).unwrap()).unwrap();
}

fn switch(ui: &mut Ui<'_>, key: &str, expected: &str) {
    let modifier = if cfg!(target_os = "macos") { "ctrl" } else { "alt" };
    ui.press(&format!("{modifier}-{key}"));
    let labels = ui.labels_in("hub-switcher");
    let name = format!("Switch hub: {expected}");
    assert!(labels.iter().any(|label| label.split(',').next() == Some(&name)), "{key}: {labels:?}");
}

#[gpui_kit::test]
fn hub_shortcuts_work_after_a_written_answer_and_an_open_menu_keeps_its_keys(
    chat: &mut TestAppContext,
    menu: &mut TestAppContext,
    away: &mut TestAppContext,
) {
    enum Focus {
        Chat,
        Menu,
        AnotherApp,
    }
    for (cx, focus) in [(chat, Focus::Chat), (menu, Focus::Menu), (away, Focus::AnotherApp)] {
        let (hub, _) = one_chat(Turn::Idle, vec![crate::chat_questions::ask("branch")]);
        let held = hub.wire().hold(|request| matches!(request, ClientRequest::ChatQuestionAnswer(_)));
        let (_dir, source) = direct_source(&hub);
        save_hubs(&source.paths.data_dir, &[STUDIO]);
        let mut ui = Ui::open_on_source(cx, source);
        ui.wait("the question", |ui| ui.visible("write"));
        ui.click("write");
        ui.input("Use main.");

        ui.press("secondary-enter");
        ui.wait("the answer in flight", |_| held.held() == 1);
        match focus {
            Focus::Chat => {}
            Focus::Menu => ui.click("hub-switcher"),
            Focus::AnotherApp => ui.send_to_back(),
        }
        held.let_go();
        ui.wait("the answer", |ui| ui.visible("call/event/1/0") && !ui.visible("skip"));

        match focus {
            Focus::Chat => {}
            Focus::Menu => {
                assert!(ui.visible(MENU));
                ui.press("escape");
                assert!(!ui.has(MENU));
            }
            Focus::AnotherApp => ui.bring_to_front(),
        }
        switch(&mut ui, "2", STUDIO);
    }
}

#[gpui_kit::test]
fn cycling_wraps_in_switcher_order_and_returns_to_the_draft(cx: &mut TestAppContext) {
    let (hub, _) = one_chat(Turn::Idle, Vec::new());
    let (_dir, source) = direct_source(&hub);
    save_hubs(&source.paths.data_dir, &[STUDIO, "Den"]);
    let mut ui = Ui::open_on_source(cx, source);
    ui.wait_for_editable_draft();
    ui.input("half");
    assert_eq!(ui.composer_text(), "half");

    switch(&mut ui, "`", STUDIO);
    assert!(!ui.has("toggle-sidebar"));
    assert!(!ui.has(look::Region::Composer.id()));
    ui.click("hub-switcher");
    ui.click_menu_item(THIS_MACHINE);
    assert!(ui.has("toggle-sidebar"));
    assert_eq!(ui.composer_text(), "half");
    switch(&mut ui, "`", STUDIO);
    switch(&mut ui, "4", STUDIO);
    switch(&mut ui, "`", "Den");
    switch(&mut ui, "`", THIS_MACHINE);
    switch(&mut ui, "~", "Den");
    switch(&mut ui, "shift-`", STUDIO);
    switch(&mut ui, "1", THIS_MACHINE);

    ui.wait_for_editable_draft();
    ui.input(" a thought");
    assert_eq!(ui.composer_text(), "half a thought");
}

#[gpui_kit::test]
fn zero_chooses_the_tenth_hub_and_cycling_reaches_the_rest(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let (_dir, source) = direct_source(&hub);
    save_hubs(
        &source.paths.data_dir,
        &[STUDIO, "Den", "Loft", "Lab", "Attic", "Desk", "Office", "Shed", "Hall", "Barn"],
    );
    let mut ui = Ui::open_on_source(cx, source);

    switch(&mut ui, "0", "Hall");
    switch(&mut ui, "`", "Barn");
    switch(&mut ui, "2", STUDIO);
    switch(&mut ui, "9", "Shed");
}

/// So a hub the app showed earlier can update while someone works on another.
#[gpui_kit::test]
fn only_the_hub_on_screen_hears_that_the_app_is_in_use(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let asked = hub.asked();
    let said = || asked.last("client_in_use")?.get("in_use")?.as_bool();
    let (_dir, source) = direct_source(&hub);
    save_hubs(&source.paths.data_dir, &[STUDIO]);
    let mut ui = Ui::open_on_source(cx, source);
    ui.cx.update(|cx| last_input_was(Some(Duration::from_secs(1)), cx));

    ui.click("hub-switcher");
    ui.click_menu_item(STUDIO);
    ui.wait("this computer's hub to hear it isn't on screen", |_| said() == Some(false));
    ui.click("hub-switcher");
    ui.click_menu_item(THIS_MACHINE);
    ui.wait("this computer's hub to hear it's on screen again", |_| said() == Some(true));
}

#[gpui_kit::test]
fn performance_stats_keep_the_tab_and_position_but_release_the_paused_sample_when_switching_hubs(
    cx: &mut TestAppContext,
) {
    let hub = TestHub::new();
    let (_dir, source) = direct_source(&hub);
    save_hubs(&source.paths.data_dir, &[STUDIO]);
    let mut ui = Ui::open_on_source(cx, source);
    choose(&mut ui, "Developer", "Show Performance Stats");
    ui.click("Network");
    let playback = ui.bounds("playback");
    ui.click("Hub connection");
    assert_eq!(ui.bounds("playback"), playback);
    ui.wait("the local hub reading", |ui| ui.shows_label("performance-stats", &format!("Connected to {THIS_MACHINE}")));
    ui.click("playback");
    assert!(ui.shows_label("performance-stats", "Resume"));
    let grip = ui.bounds("performance-header").center();
    ui.drag(grip, grip - point(px(80.0), px(50.0)));
    let moved = ui.bounds("performance-stats");

    ui.pick_item("hub-switcher", STUDIO);
    assert!(ui.has("connection-destination"));
    assert!(ui.label("connection-destination").unwrap().ends_with(STUDIO));
    assert_eq!(ui.bounds("performance-stats"), moved);
    assert!(ui.shows_label("performance-stats", "Pause"));
    ui.click("Network");
    assert!(ui.has("traffic-chart"));

    ui.click("hide-performance-stats");
    choose(&mut ui, "Developer", "Show Performance Stats");
    assert!(ui.has(("overview-row", 1_usize)));
}

#[gpui_kit::test]
fn the_palette_offers_cycling_and_other_hubs_by_name_including_after_the_tenth(cx: &mut TestAppContext) {
    let (hub, _) = one_chat(Turn::Idle, Vec::new());
    let (_dir, source) = direct_source(&hub);
    save_hubs(
        &source.paths.data_dir,
        &[STUDIO, "Den", "Loft", "Lab", "Attic", "Desk", "Office", "Shed", "Hall", "Barn"],
    );
    let mut ui = Ui::open_on_source(cx, source);
    ui.wait("the editable composer", |ui| ui.has("send") && !ui.off("send"));
    ui.press("secondary-k");
    ui.input("> hub");
    let rows = ui.labels_in("command-palette");
    for name in ["Next hub", "Previous hub", STUDIO] {
        assert!(rows.iter().any(|r| r == name), "{rows:?}");
    }
    assert!(!rows.iter().any(|r| r == THIS_MACHINE));
    ui.press("enter");
    ui.wait("next hub", |ui| ui.labels_in("hub-switcher").iter().any(|s| s.starts_with("Switch hub: Studio")));
    switch(&mut ui, "1", THIS_MACHINE);
    ui.wait("the local composer", |ui| ui.has(look::Region::Composer.id()));
    ui.press("secondary-k");
    ui.input("> barn");
    ui.press("enter");
    ui.wait("the eleventh hub", |ui| ui.labels_in("hub-switcher").iter().any(|s| s.starts_with("Switch hub: Barn")));
}
