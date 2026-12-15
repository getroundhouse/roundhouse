#![cfg(test)]

use gpui_kit::component::input::{
    Copy, Cut, DeleteToPreviousWordStart, MoveToPreviousWord, Paste, Redo, SelectAll, Undo,
};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    Action, AppContext as _, KeyContext, Keystroke, OperatingSystem, OwnedMenu, OwnedMenuItem, TestAppContext, point,
    px, size,
};
use protocol::model::{SessionStatus, WorkspaceId};
use test_hub::TestHub;

use super::expected::{items_with_their_actions_and_keys, menus_and_their_items};
use crate::support::Ui;

/// The menu and the item for About Roundhouse, which is in the app menu on a Mac and in Help elsewhere.
pub(crate) const ABOUT: (&str, &str) =
    if ON_A_MAC { ("Roundhouse", "About Roundhouse") } else { ("Help", "About Roundhouse") };
pub(crate) const SETTINGS: (&str, &str) =
    if ON_A_MAC { ("Roundhouse", "Settings…") } else { ("File", "Settings…") };
pub(crate) const CHECK_FOR_UPDATES: (&str, &str) =
    if ON_A_MAC { ("Roundhouse", "Check for Updates…") } else { ("Help", "Check for Updates…") };
pub(crate) const QUIT: (&str, &str) = if ON_A_MAC {
    ("Roundhouse", "Quit Roundhouse")
} else if cfg!(target_os = "windows") {
    ("File", "Exit")
} else {
    ("File", "Quit")
};
pub(super) const ON_A_MAC: bool = cfg!(target_os = "macos");

fn menu(ui: &Ui<'_>, name: &str) -> OwnedMenu {
    let menus = ui.cx.update(|cx| cx.get_menus()).unwrap();
    menus.into_iter().find(|menu| menu.name == name).unwrap_or_else(|| panic!("no {name} menu"))
}

/// The items of the menu `name`, with `-` for each separator.
pub(crate) fn items(ui: &Ui<'_>, name: &str) -> Vec<String> {
    let items = menu(ui, name).items.into_iter();
    items
        .map(|item| match item {
            OwnedMenuItem::Separator => "-".to_string(),
            OwnedMenuItem::Action { name, .. } => name,
            OwnedMenuItem::Submenu(menu) => menu.name.to_string(),
            OwnedMenuItem::SystemMenu(menu) => menu.name.to_string(),
        })
        .collect()
}

pub(super) fn action(ui: &Ui<'_>, menu_name: &str, name: &str) -> Box<dyn Action> {
    let action = menu(ui, menu_name).items.into_iter().find_map(|item| match item {
        OwnedMenuItem::Action { name: shown, action, .. } if shown == name => Some(action),
        _ => None,
    });
    action.unwrap_or_else(|| panic!("no {name} in the {menu_name} menu"))
}

pub(super) fn key(ui: &Ui<'_>, menu_name: &str, name: &str) -> Option<String> {
    key_for(ui, action(ui, menu_name, name).as_ref())
}

/// The key shown for `action`: on a Mac the first bound to it, which macOS shows, and elsewhere the one the kit shows,
/// which is the last bound that works where focus is, or else the last that works anywhere.
fn key_for(ui: &Ui<'_>, action: &dyn Action) -> Option<String> {
    let os = ui.cx.update(|cx| cx.platform_info().os);
    let binding = if os == OperatingSystem::Mac {
        let keymap = ui.cx.update(|cx| cx.key_bindings());
        keymap.borrow().bindings_for_action(action).next().cloned()
    } else {
        let found = |window: &gpui_kit::Window| {
            window
                .highest_precedence_binding_for_action(action)
                .or_else(|| window.highest_precedence_binding_for_action_in_context(action, KeyContext::default()))
        };
        ui.cx.update(|cx| ui.handle.update(cx, |_, window, _| found(window))).unwrap()
    }?;
    let keystrokes = binding.keystrokes().iter().map(|keystroke| keystroke.unparse(os));
    Some(keystrokes.collect::<Vec<_>>().join(" "))
}

/// Writes `keys` as the platform this runs on shows them, so `secondary-n` is `cmd-n` on a Mac and `ctrl-n` elsewhere.
pub(super) fn keyed(ui: &Ui<'_>, keys: &str) -> String {
    let os = ui.cx.update(|cx| cx.platform_info().os);
    Keystroke::parse_with_os(keys, os).unwrap().unparse(os)
}

pub(crate) fn bound_where_focus_is(ui: &mut Ui<'_>, key: &str) -> Option<Box<dyn Action>> {
    ui.frame();
    let os = ui.cx.update(|cx| cx.platform_info().os);
    let keystroke = Keystroke::parse_with_os(key, os).unwrap();
    let keymap = ui.cx.update(|cx| cx.key_bindings());
    let contexts = ui.cx.update_window(ui.handle, |_, window, _| window.context_stack()).unwrap();
    let (bindings, _) = keymap.borrow().bindings_for_input(&[keystroke], &contexts);
    bindings.first().map(|binding| binding.action().boxed_clone())
}

/// Every key bound where focus is, with what it does, of those bound by themselves rather than after another.
pub(crate) fn every_key_bound_where_focus_is(ui: &mut Ui<'_>) -> Vec<(Keystroke, Box<dyn Action>)> {
    ui.frame();
    let keymap = ui.cx.update(|cx| cx.key_bindings());
    let contexts = ui.cx.update_window(ui.handle, |_, window, _| window.context_stack()).unwrap();
    let keymap = keymap.borrow();
    let mut keys: Vec<Keystroke> = Vec::new();
    for binding in keymap.bindings() {
        if let [only] = binding.keystrokes()
            && !keys.contains(only.inner())
        {
            keys.push(only.inner().clone());
        }
    }
    let bound = |keys: Keystroke| {
        let (bindings, _) = keymap.bindings_for_input(std::slice::from_ref(&keys), &contexts);
        bindings.first().map(|binding| (keys, binding.action().boxed_clone()))
    };
    keys.into_iter().filter_map(bound).collect()
}

/// Whether the item is enabled, which is whether anything where focus is takes its action.
pub(crate) fn enabled(ui: &mut Ui<'_>, menu_name: &str, name: &str) -> bool {
    let action = action(ui, menu_name, name);
    ui.frame();
    ui.cx.update(|cx| cx.is_action_available(action.as_ref()))
}

pub(crate) fn choose(ui: &mut Ui<'_>, menu_name: &str, name: &str) {
    let action = action(ui, menu_name, name);
    ui.cx.update(|cx| cx.dispatch_action(action.as_ref()));
    ui.frame();
}

pub(super) fn on(cx: &mut TestAppContext, hub: TestHub) -> (TestHub, Ui<'_>) {
    let ui = Ui::open_on(cx, &hub);
    (hub, ui)
}

pub(super) fn in_a_workspace(cx: &mut TestAppContext, setup: impl FnOnce(&TestHub, &WorkspaceId)) -> (TestHub, Ui<'_>) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    setup(&hub, &workspace);
    let (hub, mut ui) = on(cx, hub);
    ui.wait("the workspace's chat", |ui| ui.view().selected() == Some(&workspace) && ui.transcript().is_some());
    (hub, ui)
}

/// A Mac shows the kit's keys beside them. Elsewhere the kit binds other keys, and there's no menu bar to show them.
fn the_edit_menu_has_the_text_boxs_actions(ui: &Ui<'_>) {
    let kit: [(&str, &dyn Action, &str); 6] = [
        ("Undo", &Undo, "cmd-z"),
        ("Redo", &Redo, "cmd-shift-z"),
        ("Cut", &Cut, "cmd-x"),
        ("Copy", &Copy, "cmd-c"),
        ("Paste", &Paste, "cmd-v"),
        ("Select All", &SelectAll, "cmd-a"),
    ];
    for (name, kits, shown) in kit {
        assert!(action(ui, "Edit", name).partial_eq(kits), "{name} isn't the kit's");
        if ON_A_MAC {
            assert_eq!(key(ui, "Edit", name).as_deref(), Some(shown), "{name}");
        }
    }
}

fn about_says_which_build_this_is(ui: &mut Ui<'_>) {
    choose(ui, ABOUT.0, ABOUT.1);

    ui.wait("About's alert", |ui| ui.asked().is_some());
    let (message, detail) = ui.asked().unwrap();
    assert_eq!(message, "Roundhouse", "About's alert");
    assert_eq!(detail, format!("Version {}", test_hub::BUILD), "About says which build this is");
}

/// Off the Mac, the Edit menu's keys are the kit's, which the next test checks where focus is.
#[gpui_kit::test]
fn every_menu_has_its_items_each_with_its_action_and_key_and_about_says_which_build_this_is(cx: &mut TestAppContext) {
    let (_hub, mut ui) = on(cx, TestHub::new());

    let menus = menus_and_their_items();
    let names: Vec<String> = ui.cx.update(|cx| cx.get_menus()).unwrap().iter().map(|m| m.name.to_string()).collect();
    assert_eq!(names, menus.iter().map(|(name, _)| *name).collect::<Vec<_>>(), "the menus this system has");
    for (menu, wanted) in menus {
        let shown = items(&ui, menu);
        let shown = if menu == "File" { &shown[..wanted.len()] } else { &shown[..] };
        assert_eq!(shown, wanted, "{menu}'s items, in order");
    }
    for (menu, item, does, keys) in items_with_their_actions_and_keys() {
        assert!(action(&ui, menu, item).partial_eq(does), "{menu}, {item}: what it does");
        assert_eq!(key(&ui, menu, item), keys.map(|keys| keyed(&ui, keys)), "{menu}, {item}: its key");
    }
    the_edit_menu_has_the_text_boxs_actions(&ui);
    has_find_for_what_shows(&ui);
    about_says_which_build_this_is(&mut ui);
}

/// What it does is tested by pressing its keys, in `finding.rs` for a chat and `all_files.rs` for a file's lines.
fn has_find_for_what_shows(ui: &Ui<'_>) {
    let Some(OwnedMenuItem::Submenu(find)) = menu(ui, "Edit").items.into_iter().last() else {
        panic!("Find isn't a menu at the end of Edit")
    };
    let shown: Vec<(String, Box<dyn Action>)> = find
        .items
        .into_iter()
        .filter_map(|item| match item {
            OwnedMenuItem::Action { name, action, .. } => Some((name, action)),
            _ => None,
        })
        .collect();
    let wanted: [(&str, &dyn Action, &str); 3] = [
        ("Find…", &desktop::Find, "secondary-f"),
        ("Find Next", &desktop::FindNext, "secondary-g"),
        ("Find Previous", &desktop::FindPrevious, "secondary-shift-g"),
    ];
    assert_eq!(shown.len(), wanted.len());
    for ((name, action), (wanted_name, wanted_action, wanted_key)) in shown.iter().zip(wanted) {
        assert_eq!(name, wanted_name);
        assert!(action.partial_eq(wanted_action), "{name}");
        assert_eq!(key_for(ui, action.as_ref()), Some(keyed(ui, wanted_key)), "{name}");
    }
}

pub(crate) fn can_find(ui: &mut Ui<'_>) -> bool {
    ui.frame();
    ui.cx.update(|cx| cx.is_action_available(&desktop::Find))
}

/// Off the Mac, Cmd is the Windows or Super key, which the system keeps, so what only a Mac does has no key there. Find
/// works in the chat showing, unless the subagent tab is in front, which isn't searched.
#[gpui_kit::test]
fn in_the_composer_the_app_s_keys_still_work_and_the_edit_menu_edits_it(cx: &mut TestAppContext) {
    let (_hub, mut ui) = in_a_workspace(cx, |_, _| {});
    ui.input("say:hello");
    assert!(enabled(&mut ui, "Edit", "Paste") && enabled(&mut ui, "Edit", "Select All"), "with a text box");
    assert!(can_find(&mut ui), "with a chat showing");

    let keys: [(&str, &dyn Action, bool); 4] = [
        ("secondary-h", &desktop::Hide, ON_A_MAC),
        ("alt-secondary-h", &desktop::HideOthers, ON_A_MAC),
        ("secondary-q", &desktop::Quit, true),
        ("secondary-m", &desktop::Minimize, ON_A_MAC),
    ];
    for (key, item, bound) in keys {
        let pressed = bound_where_focus_is(&mut ui, key);
        let what = format!("the app's {key}, {}, while typing", item.name());
        assert_eq!(pressed.is_some_and(|pressed| pressed.partial_eq(item)), bound, "{what}");
    }
    if !ON_A_MAC {
        assert!(bound_where_focus_is(&mut ui, "cmd-q").is_none(), "the Windows or Super key quits nothing");
    }
    let mut edits: Vec<(&str, &dyn Action)> = vec![
        ("secondary-a", &SelectAll),
        ("secondary-c", &Copy),
        ("secondary-x", &Cut),
        ("secondary-v", &Paste),
        ("secondary-z", &Undo),
    ];
    // Keys only the text box off the Mac has, which an app-wide key could take there without a Mac's tests seeing.
    if !ON_A_MAC {
        edits.extend([
            ("ctrl-y", &Redo as &dyn Action),
            ("ctrl-left", &MoveToPreviousWord),
            ("ctrl-backspace", &DeleteToPreviousWordStart),
        ]);
    }
    for (key, edit) in edits {
        let pressed = bound_where_focus_is(&mut ui, key);
        assert!(pressed.is_some_and(|pressed| pressed.partial_eq(edit)), "{key} isn't the text box's");
    }

    choose(&mut ui, "Edit", "Select All");
    choose(&mut ui, "Edit", "Cut");
    assert_eq!(ui.composer_text(), "", "Cut, after Select All");
    choose(&mut ui, "Edit", "Paste");
    choose(&mut ui, "Edit", "Paste");
    assert_eq!(ui.composer_text(), "say:hellosay:hello", "pasted twice");
    choose(&mut ui, "Edit", "Undo");
    assert_eq!(ui.composer_text(), "say:hello", "the second paste undone");

    let (pane, transcript) = (ui.pane().unwrap(), ui.transcript().unwrap());
    let chat = ui.cx.read_entity(&transcript, |t, _| t.session_id().clone());
    ui.cx.update(|cx| pane.update(cx, |p, cx| p.open_subagent_tab(chat, "call-1".into(), "Look around".into(), cx)));
    assert!(!can_find(&mut ui), "with the subagent tab in front, which isn't searched");
}

#[gpui_kit::test]
fn performance_stats_request_no_animation_frames_and_stop_when_hidden_from_the_menu_or_card(cx: &mut TestAppContext) {
    let (_hub, mut ui) = on(cx, TestHub::new());
    let measuring =
        |ui: &mut Ui<'_>| ui.cx.update_window(ui.handle, |_, window, _| window.frame_history().is_some()).unwrap();
    assert!(!measuring(&mut ui));
    assert!(!ui.has("performance-stats"));
    choose(&mut ui, "Developer", "Show Performance Stats");
    assert!(ui.has("performance-stats"));
    assert!(measuring(&mut ui));
    ui.cx
        .update_window(ui.handle, |_, window, cx| {
            assert_eq!(window.simulate_next_frame(cx), 0);
        })
        .unwrap();
    choose(&mut ui, "Developer", "Hide Performance Stats");
    assert!(!ui.has("performance-stats"));
    assert!(!measuring(&mut ui));
    assert_eq!(items(&ui, "Developer"), ["Show Performance Stats"]);

    choose(&mut ui, "Developer", "Show Performance Stats");
    ui.click("playback");
    ui.click("hide-performance-stats");
    assert!(!ui.has("performance-stats"));
    assert!(!measuring(&mut ui));
    assert_eq!(items(&ui, "Developer"), ["Show Performance Stats"]);
}

#[gpui_kit::test]
fn performance_stats_stay_in_the_bottom_right_until_dragged_and_snap_back_near_home_or_on_double_click(
    cx: &mut TestAppContext,
) {
    let (_hub, mut ui) = in_a_workspace(cx, |_, _| {});
    ui.cx.simulate_window_resize(ui.handle, size(px(1320.0), px(860.0)));
    choose(&mut ui, "Developer", "Show Performance Stats");
    let margin = look::Space::Medium.size();
    let home = |ui: &mut Ui<'_>| {
        let viewport = ui.cx.update_window(ui.handle, |_, window, _| window.viewport_size()).unwrap();
        let card = ui.bounds("performance-stats");
        assert_eq!(card.size.width, px(408.0));
        assert_eq!(card.bottom_right(), point(viewport.width - margin, viewport.height - margin));
        card
    };
    let opened = home(&mut ui);
    assert_eq!(opened.left(), ui.bounds(look::Region::RightSidebar.id()).left() + margin);
    ui.cx.simulate_window_resize(ui.handle, size(px(970.0), px(680.0)));
    let resized = home(&mut ui);
    assert_ne!(resized.origin, opened.origin);

    let grip = ui.bounds("performance-header").center();
    let moved = point(px(-110.0), px(-45.0));
    ui.drag(grip, grip + moved);
    let floating = ui.bounds("performance-stats");
    assert!((floating.origin - (resized.origin + moved)).magnitude() < 1.0, "follows the pointer");

    let smaller = size(px(810.0), px(580.0));
    ui.cx.simulate_window_resize(ui.handle, smaller);
    let fitted = ui.bounds("performance-stats");
    assert!(fitted.right() < smaller.width && fitted.bottom() < smaller.height);
    ui.cx.simulate_window_resize(ui.handle, size(px(970.0), px(680.0)));
    assert_eq!(ui.bounds("performance-stats"), floating);

    ui.drag(grip + moved, grip - point(px(6.0), px(5.0)));
    assert_eq!(home(&mut ui), resized);
    ui.cx.simulate_window_resize(ui.handle, size(px(1190.0), px(820.0)));
    let larger = home(&mut ui);

    let grip = ui.bounds("performance-header").center();
    ui.drag(grip, point(px(40.0), grip.y));
    let left = ui.bounds("performance-stats");
    assert_eq!(left.bottom_left(), point(margin, larger.bottom()));

    ui.cx.update_window(ui.handle, |_, window, cx| window.double_click("performance-header", cx)).unwrap();
    assert_eq!(home(&mut ui), larger);
}
