#![cfg(test)]

use gpui_kit::TestAppContext;
use protocol::model::SessionStatus;

use crate::support::{Ui, one_chat, open_on_the_chat};

#[gpui_kit::test]
fn resting_on_a_workspace_s_name_shows_where_it_is_and_its_button_copies_the_path_until_the_pointer_has_gone(
    cx: &mut TestAppContext,
) {
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let id = hub.workspaces()[0].id.clone();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let path = |ui: &Ui| ui.view().records().workspace(&id).and_then(|workspace| workspace.path.clone());
    assert!(path(&ui).is_some(), "the record says where its worktree is");

    ui.hover("workspace-title");
    assert!(!ui.has("workspace-card"), "passing over the name shows nothing");
    ui.wait_out_a_tooltip();
    assert!(ui.visible("workspace-card"), "resting on it does");
    assert!(!ui.has("station"), "a custom name has no train");
    ui.hover("workspace-path-row");
    ui.click("copy-workspace-path");

    let copied = ui.cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied, path(&ui), "the worktree's whole path");

    // The composer's button, well away from the card, which covers what's under the header.
    ui.hover("send");
    assert!(ui.visible("workspace-card"), "the pointer could still be on its way to the button");
    ui.wait_out_a_tooltip();
    ui.wait("the card to go", |ui| !ui.has("workspace-card"));
}

#[test]
fn every_name_the_hub_assigns_has_a_station() {
    for name in hub::workspace_names() {
        assert!(client_ui::Station::for_workspace(name).is_some(), "{name}");
    }
}

fn station_hub() -> (test_hub::TestHub, protocol::model::SessionId) {
    let hub = test_hub::TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "sants-4");
    hub.update_workspace(&workspace, |workspace| {
        workspace.title = protocol::model::Title::tidied("Add the timetable");
        workspace.path = Some("/Users/ada/Developer/roundhouse/workspaces/signals/sants-4".into());
    });
    let chat = hub.chat(&workspace, SessionStatus::Idle, vec![]);
    (hub, chat)
}

fn show_card(ui: &mut Ui<'_>) {
    ui.hover("workspace-title");
    ui.wait_out_a_tooltip();
    ui.wait("the workspace card", |ui| ui.visible("workspace-card"));
}

#[gpui_kit::test]
fn the_card_copies_the_numbered_name_the_whole_path_and_the_workspace_link_even_with_a_title(cx: &mut TestAppContext) {
    let (hub, chat) = station_hub();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    show_card(&mut ui);
    let link = protocol::link::Link::Workspace(ui.view().selected().unwrap().clone());
    ui.click("copy-workspace-link");
    assert_eq!(ui.cx.read_from_clipboard().and_then(|item| item.text()), Some(link.to_string()));
    ui.hover("workspace-name-row");
    ui.click("copy-workspace-name");
    assert_eq!(ui.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("sants-4"));
    ui.hover("workspace-path-row");
    ui.click("copy-workspace-path");
    assert_eq!(
        ui.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(),
        Some("/Users/ada/Developer/roundhouse/workspaces/signals/sants-4")
    );
}

#[gpui_kit::test]
fn only_the_row_under_the_pointer_shows_copy_and_nothing_moves(cx: &mut TestAppContext) {
    let (hub, chat) = station_hub();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    show_card(&mut ui);
    let shown = |ui: &mut Ui| (ui.visible("copy-workspace-name"), ui.visible("copy-workspace-path"));
    let bounds = |ui: &mut Ui| {
        ["workspace-card", "station", "copy-workspace-name", "copy-workspace-path"].map(|id| ui.bounds(id))
    };
    let before = bounds(&mut ui);
    let [_, train, copy_name, copy_path] = before;
    assert!(copy_name.right() < train.left(), "Copy is reached before the train");
    assert_eq!(train.right(), copy_path.right(), "the train is at the right edge of the row");
    assert_eq!(shown(&mut ui), (false, false));
    assert!(ui.visible("station"));
    for (row, button, expected) in [
        ("workspace-name-row", "copy-workspace-name", (true, false)),
        ("workspace-path-row", "copy-workspace-path", (false, true)),
    ] {
        ui.hover(row);
        assert_eq!(shown(&mut ui), expected);
        assert_eq!(bounds(&mut ui), before);
        ui.hover(button);
        assert_eq!(shown(&mut ui), expected);
        assert_eq!(bounds(&mut ui), before);
    }
    ui.hover("workspace-title");
    assert_eq!(shown(&mut ui), (false, false));
    assert!(ui.visible("station"));
}

#[gpui_kit::test]
fn the_train_opens_in_place_and_back_returns_to_the_workspace(cx: &mut TestAppContext) {
    let (hub, chat) = station_hub();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    show_card(&mut ui);
    let above = ui.bounds("workspace-card").origin;
    let copy = ui.bounds("copy-workspace-name");
    let icon = ui.bounds("station");
    ui.hover("station");
    ui.wait_out_a_tooltip();
    ui.redraw();
    assert!(ui.visible("copy-workspace-name"));
    assert!(!ui.visible("copy-workspace-path"));
    assert!(ui.bounds("station").size.width > icon.size.width);
    assert_eq!(ui.bounds("station").right(), icon.right());
    assert!(ui.bounds("station").left() > copy.right());
    assert_eq!(ui.bounds("copy-workspace-name"), copy);
    ui.click("station");
    assert!(ui.visible("station-back"));
    assert_eq!(ui.bounds("workspace-card").origin, above);
    assert!(!ui.has("copy-workspace-name"));
    assert!(ui.cx.opened_url().is_none());
    ui.click("station-wikipedia");
    assert_eq!(ui.cx.opened_url().as_deref(), Some("https://en.wikipedia.org/wiki/Barcelona_Sants_railway_station"));
    ui.click("station-back");
    assert!(ui.visible("station"));
    assert!(!ui.has("station-back"));
    ui.hover("send");
    ui.wait_out_a_tooltip();
    assert!(!ui.has("workspace-card"));
}

#[gpui_kit::test]
fn opening_the_station_leaves_neither_button_under_the_train_or_its_name(cx: &mut TestAppContext) {
    let hub = test_hub::TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ogilvie-2");
    let chat = hub.chat(&workspace, SessionStatus::Idle, vec![]);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    show_card(&mut ui);
    let icon = ui.bounds("station");
    ui.hover("station");
    ui.wait_out_a_tooltip();
    let expanded = ui.bounds("station");
    assert!(expanded.size.width > icon.size.width);
    ui.click_at(icon.center());
    for button in ["station-back", "station-wikipedia"] {
        let bounds = ui.bounds(button);
        assert!(bounds.intersect(&icon).is_empty(), "{button} under the train");
        assert!(bounds.intersect(&expanded).is_empty(), "{button} under the station name");
    }
}

#[gpui_kit::test]
fn the_keyboard_reveals_the_station_and_opens_it(cx: &mut TestAppContext) {
    let (hub, chat) = station_hub();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let found = (0..40).any(|_| {
        ui.press("tab");
        ui.visible("station")
    });
    assert!(found, "Tab reaches the workspace title");
    assert!(ui.visible("copy-workspace-name"));
    assert!(ui.visible("copy-workspace-path"));
    let icon = ui.bounds("station");
    ui.press("tab");
    ui.press("enter");
    assert_eq!(ui.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("sants-4"));
    ui.press("tab");
    ui.wait_out_a_tooltip();
    ui.redraw();
    assert!(ui.bounds("station").size.width > icon.size.width);
    ui.press("enter");
    assert!(ui.visible("station-back"));
    ui.press("escape");
    assert!(!ui.has("workspace-card"));
    ui.press("tab");
    ui.press("shift-tab");
    assert!(ui.visible("station"), "returning to the title opens the workspace details");
    ui.press("escape");
    assert!(!ui.has("workspace-card"), "Escape also works on the title");
}

#[gpui_kit::test]
fn the_map_asks_for_frames_only_during_its_visit_to_the_station(cx: &mut TestAppContext) {
    use look::motion::{FADE, OPENS, SCROLL};

    let (hub, chat) = station_hub();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.allow_motion();
    show_card(&mut ui);
    ui.settle(OPENS);
    let icon = ui.bounds("station");
    ui.hover("station");
    ui.settle(FADE);
    assert!(ui.bounds("station").size.width > icon.size.width);
    ui.click("station");
    assert!(ui.play(SCROLL / 2) > 0, "the map zooms in");
    assert!(ui.play(SCROLL / 2) > 0, "the country lights up");
    ui.play(SCROLL);
    assert!(ui.play(SCROLL) > 0, "the rings keep moving after the country lights up");
    ui.play(std::time::Duration::from_secs(60));
    assert!(ui.has("station-back"));
    assert!(ui.play(SCROLL) > 0, "the rings are still pulsing a minute later");

    ui.click("station-back");
    ui.play(SCROLL);
    assert_eq!(ui.play(SCROLL), 0, "going back stops the rings");
    ui.click("station");
    ui.play(SCROLL * 2);
    assert!(ui.play(SCROLL) > 0, "a new visit starts the rings again");
    ui.press("escape");
    ui.play(SCROLL);
    assert_eq!(ui.play(SCROLL), 0, "closing the card stops the rings");

    ui.cx.update(|cx| cx.set_reduce_motion(true));
    show_card(&mut ui);
    ui.click("station");
    ui.bring_the_next_frame();
    assert_eq!(ui.play(SCROLL), 0, "Reduce Motion leaves the station still");
}

#[gpui_kit::test]
fn escape_and_a_click_outside_dismiss_the_station_and_it_reopens_on_workspace_details(cx: &mut TestAppContext) {
    let (hub, chat) = station_hub();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    show_card(&mut ui);
    ui.click("station");
    assert!(ui.visible("station-back"));
    ui.press("escape");
    assert!(!ui.has("workspace-card"));
    show_card(&mut ui);
    assert!(ui.visible("station"));
    ui.click("station");
    ui.click("toggle-diff");
    assert!(!ui.has("workspace-card"));
}
