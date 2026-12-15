use client_core::marking::Mark;
use gpui_kit::component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
use gpui_kit::{App, Menu, MenuItem, OsAction, SystemMenuType, Window};

use crate::workspace_pane::Showing;
use crate::{
    About, AddRepository, ArchiveWorkspace, CheckForUpdates, CloseChat, Find, FindNext, FindPrevious, GoBack,
    GoForward, Hide, HideOthers, MarkWorkspace, Minimize, NewChat, NewTerminal, NewWorkspace, NextChat, NextWorkspace,
    OpenSettings, PreviousChat, PreviousWorkspace, Quit, SaveFile, ShowAll, ToggleDiff, TogglePerformanceStats,
    ToggleSidebar, Zoom,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum System {
    Mac,
    Windows,
    Linux,
}

impl System {
    pub(crate) const THIS: Self = if cfg!(target_os = "macos") {
        Self::Mac
    } else if cfg!(target_os = "windows") {
        Self::Windows
    } else {
        Self::Linux
    };

    pub(crate) const fn draws_the_menus(self) -> bool {
        match self {
            System::Mac => false,
            System::Windows | System::Linux => true,
        }
    }
}

/// macOS shows only what it was last given, and the menus the app draws are drawn from what it last gave GPUI, so the
/// window gives them again when this changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Says {
    pub(crate) sidebar_open: bool,
    pub(crate) diff_open: bool,
    pub(crate) performance_stats: bool,
    /// What ⌘W closes, rather than the chat behind it when it's a tab.
    pub(crate) showing: Showing,
    /// `None` while there's nothing to mark, when the item is greyed out.
    pub(crate) marking: Option<Mark>,
}

/// macOS reads each item's key from the bindings each time the bar is given, so they're bound first.
pub(crate) fn set(build_version: &'static str, cx: &mut App) {
    show(Says::default(), cx);
    cx.on_action(move |_: &About, cx| about(build_version, cx));
    cx.on_action(|_: &CheckForUpdates, cx| crate::updates::check_now(cx));
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &Quit, cx| crate::app::quit(cx));
    cx.on_action(|_: &Minimize, cx| in_front(cx, Window::minimize_window));
    cx.on_action(|_: &Zoom, cx| in_front(cx, Window::zoom_window));
}

pub(crate) fn show(says: Says, cx: &mut App) {
    cx.set_menus(menus(System::THIS, says));
}

/// Elsewhere there's no app menu: its Settings… and Quit end File, and About and Check for Updates… are in Help.
pub(super) fn menus(system: System, says: Says) -> Vec<Menu> {
    let stats = if says.performance_stats { "Hide Performance Stats" } else { "Show Performance Stats" };
    let developer = Menu::new("Developer").items([MenuItem::action(stats, TogglePerformanceStats)]);
    match system {
        System::Mac => {
            vec![
                app_menu(),
                file_menu(system, says),
                edit_menu(),
                view_menu(system, says),
                developer,
                window_menu(),
                help_menu(system),
            ]
        }
        System::Windows | System::Linux => {
            vec![file_menu(system, says), edit_menu(), view_menu(system, says), developer, help_menu(system)]
        }
    }
}

fn app_menu() -> Menu {
    // macOS names the first menu after the app, whatever it's called here.
    Menu::new("Roundhouse").items([
        MenuItem::action("About Roundhouse", About),
        MenuItem::action("Check for Updates…", CheckForUpdates),
        MenuItem::separator(),
        MenuItem::action("Settings…", OpenSettings),
        MenuItem::os_submenu("Services", SystemMenuType::Services),
        MenuItem::separator(),
        MenuItem::action("Hide Roundhouse", Hide),
        MenuItem::action("Hide Others", HideOthers),
        MenuItem::action("Show All", ShowAll),
        MenuItem::separator(),
        MenuItem::action(quits(System::Mac), Quit),
    ])
}

/// ⌘W closes the file tab, the subagent tab or the proposal tab while it shows, so the item says so then. Marking is
/// here since a right-click menu shows no keys, and archiving for a terminal off the Mac, where its key is taken. Save
/// saves what's typed in a file, and is greyed out elsewhere, since only the file tab takes it.
fn file_menu(system: System, says: Says) -> Menu {
    let close = match says.showing {
        Showing::Chat => "Close Chat",
        Showing::File => "Close File Tab",
        Showing::Subagent => "Close Subagent Tab",
        Showing::Terminal => "Close Terminal",
        Showing::Proposal => "Close Proposal Tab",
    };
    let mut items = vec![
        MenuItem::action("New Workspace", NewWorkspace),
        MenuItem::action("New Chat", NewChat),
        MenuItem::action("New Terminal", NewTerminal),
        MenuItem::action("Add Project…", AddRepository),
        MenuItem::separator(),
        MenuItem::action(close, CloseChat),
        MenuItem::action("Save", SaveFile),
        MenuItem::action(marks(says.marking), MarkWorkspace),
        MenuItem::action("Archive Workspace", ArchiveWorkspace),
    ];
    match system {
        System::Mac => {}
        System::Windows | System::Linux => items.extend([
            MenuItem::separator(),
            MenuItem::action("Settings…", OpenSettings),
            MenuItem::separator(),
            MenuItem::action(quits(system), Quit),
        ]),
    }
    Menu::new("File").items(items)
}

fn marks(marking: Option<Mark>) -> &'static str {
    match marking {
        Some(Mark::Read) => "Mark as Read",
        Some(Mark::Unread) | None => "Mark as Unread",
    }
}

fn quits(system: System) -> &'static str {
    match system {
        System::Mac => "Quit Roundhouse",
        System::Windows => "Exit",
        System::Linux => "Quit",
    }
}

/// The kit's text boxes handle the first of these, so each is greyed out where none has focus. macOS sends them to its
/// own text fields first.
fn edit_menu() -> Menu {
    Menu::new("Edit").items([
        MenuItem::os_action("Undo", Undo, OsAction::Undo),
        MenuItem::os_action("Redo", Redo, OsAction::Redo),
        MenuItem::separator(),
        MenuItem::os_action("Cut", Cut, OsAction::Cut),
        MenuItem::os_action("Copy", Copy, OsAction::Copy),
        MenuItem::os_action("Paste", Paste, OsAction::Paste),
        MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
        MenuItem::separator(),
        MenuItem::submenu(Menu::new("Find").items([
            MenuItem::action("Find…", Find),
            MenuItem::action("Find Next", FindNext),
            MenuItem::action("Find Previous", FindPrevious),
        ])),
    ])
}

/// On a Mac, macOS adds Enter Full Screen at the bottom.
fn view_menu(system: System, says: Says) -> Menu {
    let sidebar = if says.sidebar_open { "Hide Sidebar" } else { "Show Sidebar" };
    let diff = if says.diff_open { "Hide Diff" } else { "Show Diff" };
    let mut items = vec![
        MenuItem::action(sidebar, ToggleSidebar),
        MenuItem::action(diff, ToggleDiff),
        MenuItem::separator(),
        MenuItem::action("Back", GoBack),
        MenuItem::action("Forward", GoForward),
        MenuItem::action("Previous Workspace", PreviousWorkspace),
        MenuItem::action("Next Workspace", NextWorkspace),
        MenuItem::separator(),
        MenuItem::action("Previous Tab", PreviousChat),
        MenuItem::action("Next Tab", NextChat),
    ];
    match system {
        System::Mac => items.push(MenuItem::separator()),
        System::Windows | System::Linux => {}
    }
    Menu::new("View").items(items)
}

/// Named Window, so GPUI makes it the system's window menu. macOS puts its items above these, since it doesn't know
/// them as its own Minimize and Zoom, so a separator keeps them a group.
fn window_menu() -> Menu {
    Menu::new("Window").items([
        MenuItem::separator(),
        MenuItem::action("Minimize", Minimize),
        MenuItem::action("Zoom", Zoom),
    ])
}

fn help_menu(system: System) -> Menu {
    let mut items = vec![MenuItem::action("Keyboard Shortcuts…", crate::KeyboardShortcuts)];
    if system != System::Mac {
        items.extend([
            MenuItem::separator(),
            MenuItem::action("Check for Updates…", CheckForUpdates),
            MenuItem::separator(),
            MenuItem::action("About Roundhouse", About),
        ]);
    }
    Menu::new("Help").items(items)
}

fn about(build_version: &str, cx: &mut App) {
    let version = format!("Version {build_version}");
    crate::asking::tell("Roundhouse", version, cx);
}

/// Does `act` to the window in front once the action that asked for it is done, since GPUI lends a window out while
/// an action goes through it.
fn in_front(cx: &mut App, act: fn(&Window)) {
    cx.defer(move |cx| {
        if let Some(window) = cx.active_window() {
            // Fails only for a window that has closed since, which has nothing left to do it to.
            window.update(cx, |_, window, _| act(window)).ok();
        }
    });
}
