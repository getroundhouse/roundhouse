//! The desktop app. It only talks to a hub, through `client-core`, as the CLI does.

mod accessibility_focus;
pub mod all_files;
pub mod app;
pub mod appimage;
mod asking;
mod assets;
mod attached;
pub mod changes;
pub mod checkout;
mod composing;
pub mod computer_access;
pub mod conversing;
pub mod dictating;
mod dock;
#[cfg(test)]
mod executor_waits;
pub mod file_comments;
pub mod file_diff;
mod file_header;
mod file_image;
mod file_tree;
pub mod file_view;
mod github_app_pages;
mod haptics;
mod home;
pub mod image_diff;
mod keys;
pub mod last_input;
mod limits;
mod log;
mod long_lines;
mod loopback;
pub mod lost_release;
mod machine;
mod main_window;
mod manifest_flow;
pub mod menu_bar;
mod menus;
mod names;
pub mod new_workspace;
mod notifications;
pub use client_ui::patch;
mod permissions;
mod preferences;
mod prompt_cache;
pub mod pull_request;
pub mod reading_aloud;
mod rename;
mod reorder;
pub use client_ui::review;
mod runtime;
mod saving;
mod says_more;
mod settings;
pub mod shared_choice;
mod sidebar;
pub mod sidebar_tabs;
mod sides;
mod sounds;
pub mod system_opens;
mod timers;
mod tool_sign_in;
pub mod updates;
mod waiting_line;
mod warnings;
pub mod why_quit;
#[cfg(target_os = "windows")]
mod window_handle;
mod window_place;
pub mod workspace_pane;

use anyhow::Context as _;
pub use assets::Assets;
use checkout::Checkout;
pub use dictation_ui::{CancelDictation, HoldToDictate};
use gpui_kit::{AnyWindowHandle, App, AppContext, Entity, Task, TitlebarOptions, WindowOptions, actions, point};
pub use main_window::quit_once_it_closes;
pub use permissions::{AgentPermission, ListedApp, Permission, Standing};
pub use timers::Timers;
pub use window_place::Opens;

#[cfg(any(test, feature = "testing"))]
pub const ORDER_HOLDS_FOR: std::time::Duration = reorder::HOLDS_FOR;

#[cfg(any(test, feature = "testing"))]
pub use runtime::{app_tasks, shutdown_deadline, use_app_runtime};
#[cfg(any(test, feature = "testing"))]
pub use saving::quitting_waits_for;

#[cfg(any(test, feature = "testing"))]
pub const WINDOW_SETTLES_AFTER: std::time::Duration = window_place::SETTLES_AFTER;

#[cfg(any(test, feature = "testing"))]
pub use dock::says as dock_badge;
#[cfg(any(test, feature = "testing"))]
pub use loopback::browsing;
#[cfg(any(test, feature = "testing"))]
pub use manifest_flow::browsing as github_app_browsing;
/// It has the app read them again, as it does when its window comes in front, for a picture of the app, whose
/// window can't be sent to the back.
#[cfg(any(test, feature = "testing"))]
pub use permissions::{
    asked_for as permissions_asked_for, opened_for as permissions_opened,
    opened_for_agents as agent_permissions_opened, read_again as read_permissions, set_standing as set_permission,
};
#[cfg(any(test, feature = "testing"))]
pub use sounds::played as sounds_played;

actions!(
    roundhouse,
    [
        About,
        CheckForUpdates,
        Hide,
        HideOthers,
        ShowAll,
        OpenSettings,
        CloseSettings,
        CloseSettingsPanel,
        FindSetting,
        Quit,
        Minimize,
        Zoom,
        ToggleMenus,
        TogglePerformanceStats,
        OpenPalette,
        KeyboardShortcuts,
        ExpandPalette,
        LeavePalette,
        SearchTranscripts,
        NewWorkspace,
        AddRepository,
        ArchiveWorkspace,
        MarkWorkspace,
        ToggleSidebar,
        ToggleDiff,
        FlipImage,
        CreatePullRequest,
        StopAgent,
        ConversationMode,
        GoBack,
        GoForward,
        NextWorkspace,
        PreviousWorkspace,
        NewChat,
        NewTerminal,
        CloseChat,
        NextChat,
        PreviousChat,
        TogglePlanMode,
        ResetModel,
        Find,
        ToggleChatDiagnostics,
        FindNext,
        FindPrevious,
        SaveFile,
        ChatPageUp,
        ChatPageDown,
        BackToComposer,
    ]
);

/// `checkout` is `None` for a stamped build, or a picture of the app. The task ends once the window is open.
pub fn open_main_window(
    hub: app::HubSource,
    checkout: Option<Checkout>,
    opens: Opens,
    cx: &mut App,
) -> Task<anyhow::Result<(AnyWindowHandle, Entity<app::AppView>)>> {
    // Before any notification, which Windows shows only for an app that has said what it's called.
    runtime::ensure_for_window(hub.runtime().clone(), cx);
    cx.set_app_identity(notifications::APP_ID, "Roundhouse");
    gpui_kit::component::notification::on_application_response(cx, |response, cx| {
        app::notification_clicked(&response, cx);
    });
    settings::load(&hub.paths.data_dir, cx);
    preferences::load(opens, &hub.paths.data_dir, cx);
    accessibility_focus::install();
    keys::set(cx);
    dictation_ui::install(dictating::source(), cx);
    dictating::start(&hub.paths.data_dir, hub.build_version, cx);
    conversing::start(&hub.paths.data_dir, cx);
    reading_aloud::start(cx);
    menus::set(hub.build_version, cx);
    std::thread::spawn(look::preload_highlighting);
    let (display_id, window_bounds) = window_place::open_at(opens, &hub.paths.data_dir, cx);
    let options = WindowOptions {
        window_bounds: Some(window_bounds),
        window_min_size: Some(window_place::minimum_size()),
        display_id,
        // No system title bar: the sidebar and the workspace header run to the top edge. The title still names the
        // window in the Window menu and Mission Control.
        titlebar: Some(TitlebarOptions {
            title: Some(checkout.as_ref().map_or_else(|| "Roundhouse".to_string(), Checkout::window_title).into()),
            appears_transparent: true,
            traffic_light_position: Some(point(sides::WINDOW_BUTTONS_INSET, sides::WINDOW_BUTTONS_INSET)),
        }),
        // The app moves the window itself, from the strip along the top. GPUI says AppKit's own handling
        // there holds back each click while it waits for a double click, from macOS 27 on.
        app_owns_titlebar_drag: true,
        focus: true,
        show: true,
        ..Default::default()
    };
    let opening = gpui_kit::open_window(options, cx, move |window, cx| {
        look::apply(look::Combination::COMPUTER, cx);
        look::Combination::give_the_apps_to(window, cx);
        window.activate_window();
        cx.new(|cx| {
            window_place::follow(window, cx);
            app::hubs::Hubs::new(hub, checkout, window, cx)
        })
    });
    cx.spawn(async move |cx| {
        let (handle, hubs) = opening.await?;
        Ok(cx.update(|cx| {
            main_window::keep(handle, cx);
            (handle, hubs.read(cx).active())
        }))
    })
}

/// Velopack relaunched us after Quit. Leave the matching hub running without starting the UI.
pub fn start_hub_only(build: protocol::Build) -> anyhow::Result<()> {
    let paths = app::HubSource::paths()?;
    log::start(Some(&paths));
    local_hub::Daemon::find(build, |name| std::env::var_os(name))?.start_if_needed(&paths)?;
    Ok(())
}

fn start_client_runtime() -> client_dial::ClientRuntime {
    match client_dial::ClientRuntime::new("roundhouse-client") {
        Ok(runtime) => runtime,
        Err(error) => {
            tracing::error!(name: "app.runtime_failed", %error, "Couldn't start the client runtime");
            std::process::exit(1);
        }
    }
}

fn install_platform_globals(installed: Option<String>, cx: &mut App) {
    // Only the app as it runs plays sounds, shows a badge on the Dock, opens a file in another app, and asks the
    // system for permissions and about the keyboard, so a test or a picture of the app is quiet, leaves the Dock
    // alone and keeps to itself.
    if let Some(version) = installed {
        cx.set_global(app::Installed(version));
    }
    cx.set_global(sounds::Speaker);
    cx.set_global(dock::Tile);
    cx.set_global(system_opens::SystemOpens);
    cx.set_global(permissions::System::THIS_MACHINES);
    dictation_ui::watch_keyboard(cx);
    dictation_ui::watch_other_apps(cx);
    cx.set_global(machine::Machine::this_one());
    cx.set_global(Timers::DEFAULT);
}

pub fn run(build: protocol::Build, checkout: Option<Checkout>, installed: Option<String>) {
    let paths = app::HubSource::paths();
    log::start(paths.as_ref().ok());
    tracing::info!(name: "app.started", version = build.version(), pid = std::process::id(), "Started");
    // Opening the app on Windows while a copy keeps running in the system tray brings that copy's window back, as
    // macOS does by itself, below, and opens no second copy.
    if paths.as_ref().is_ok_and(|paths| menu_bar::bring_back_running(&paths.data_dir)) {
        tracing::info!(name: "app.brought_back", "Brought back the copy already running in the system tray");
        if checkout.is_some() {
            eprintln!("Quit at once, since a copy already running in the system tray brought its window back instead");
        }
        return;
    }
    let client_runtime = start_client_runtime();
    let runtime_handle = client_runtime.handle().clone();
    let app_runtime_handle = runtime_handle.clone();
    let shutdown_deadline = runtime::ShutdownDeadline::default();
    let app_shutdown_deadline = shutdown_deadline.clone();
    let app = gpui_kit::application().with_assets(Assets);
    // Opening the app while it runs in the menu bar, such as from the Finder, brings its window back.
    app.on_reopen(menu_bar::come_back);
    app.run(move |cx| {
        gpui_kit::init(cx);
        runtime::install(app_runtime_handle.clone(), app_shutdown_deadline, cx);
        install_platform_globals(installed, cx);
        cx.activate(true);
        main_window::quit_once_it_closes(|cx| cx.quit(), cx);
        why_quit::say(checkout.as_ref(), cx);
        if let Ok(paths) = &paths {
            app::client_key::start(paths);
        }
        let hub = paths.and_then(|paths| {
            let daemon = local_hub::Daemon::find(build, |name| std::env::var_os(name))
                .context("finding the daemon next to this binary")?;
            Ok(app::HubSource::local(runtime_handle, paths, daemon, build))
        });
        let opening = hub.map(|hub| {
            if let Some(home) = std::env::home_dir() {
                computer_access::start(process::Environment::NONE, home, cx);
            }
            let data_dir = hub.paths.data_dir.clone();
            let window = open_main_window(hub, checkout, Opens::WhereItWasLeft, cx);
            async move { window.await.map(|_| data_dir) }
        });
        cx.spawn(async move |cx| {
            let opened = match opening {
                Ok(opening) => opening.await,
                Err(e) => Err(e),
            };
            match opened {
                Ok(data_dir) => cx.update(|cx| {
                    updates::start(&data_dir, app_runtime_handle, cx);
                    menu_bar::start(build, &data_dir, cx);
                }),
                Err(e) => {
                    tracing::error!(name: "app.unopened", error = format!("{e:#}"), "Couldn't open a window");
                    // Not by quitting, which exits with 0, as an app that someone quit does. Nothing is open to wait
                    // for.
                    std::process::exit(1);
                }
            }
        })
        .detach();
    });
    let deadline = shutdown_deadline.take().unwrap_or_else(|| std::time::Instant::now() + Timers::DEFAULT.keeping);
    client_runtime.shutdown_until(deadline);
}

pub use settings::screens as settings_pages;
