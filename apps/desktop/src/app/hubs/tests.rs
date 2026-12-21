use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, TestAppContext};

use super::*;
use crate::app::{AppView, HubSource, PairedHub};

/// The one hub the tests pair with. `link` names its relay, which is what tells one pairing of it from another.
pub(in crate::app) fn remote(link: &str) -> PairedHub {
    PairedHub {
        hub_name: "Test Mac".into(),
        hub_key: "ab".repeat(32).into(),
        relay: Some(format!("https://{link}.example/")),
        direct: Vec::new(),
    }
}

/// Each view stops listening to its link before the scheduler runs, and the model's answer to whether it runs here is
/// known at once, so nothing done on another thread wakes the scheduler from there or changes anything here.
pub(crate) fn host(
    cx: &mut TestAppContext,
) -> (tempfile::TempDir, client_dial::ClientRuntime, AnyWindowHandle, Entity<Hubs>) {
    let dir = tempfile::tempdir().unwrap();
    let paths = protocol::paths::resolve(|name| match name {
        protocol::paths::ENV_HOME => Some(dir.path().join("data").display().to_string()),
        protocol::paths::ENV_WORKSPACES => Some(dir.path().join("workspaces").display().to_string()),
        _ => None,
    })
    .unwrap();
    let runtime = client_dial::ClientRuntime::new("test-client").unwrap();
    let mut source = HubSource::local(
        runtime.handle().clone(),
        paths,
        local_hub::Daemon::in_place(dir.path().join("unused")),
        protocol::Build::UNSTAMPED,
    );
    source.build_version = "test";
    let handle = runtime.handle().clone();
    let opening = cx.update(|cx| {
        gpui_kit::init(cx);
        look::apply(look::Combination::COMPUTER, cx);
        dictation_ui::install(crate::dictating::source(), cx);
        crate::dictating::start_known(&source.paths.data_dir, source.build_version, cx);
        crate::runtime::ensure_for_window(handle, cx);
        gpui_kit::open_window(gpui_kit::WindowOptions::default(), cx, |window, cx| {
            look::Combination::give_the_apps_to(window, cx);
            let host = cx.new(|cx| Hubs::new(source, None, window, cx));
            host.read(cx).active().update(cx, |view, _| view.following = None);
            host
        })
    });
    let (window, host) = cx.foreground_executor().block_test(opening).unwrap();
    (dir, runtime, window, host)
}

pub(in crate::app) fn pick(
    remote: Option<PairedHub>,
    window: AnyWindowHandle,
    host: &Entity<Hubs>,
    cx: &mut TestAppContext,
) -> Entity<AppView> {
    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                select(remote, window, cx);
                let view = host.read(cx).active();
                view.update(cx, |view, _| view.following = None);
                view
            })
            .unwrap()
    })
}

fn in_window(
    window: AnyWindowHandle,
    cx: &mut TestAppContext,
    run: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App),
) {
    cx.update(|cx| window.update(cx, |_, window, cx| run(window, cx)).unwrap());
}

#[gpui_kit::test]
fn back_leaves_settings_on_every_hub(cx: &mut TestAppContext) {
    let (_dir, _runtime, window, host) = host(cx);
    let local = cx.read(|cx| host.read(cx).active());
    in_window(window, cx, |window, cx| {
        local.update(cx, |view, cx| view.open_settings(window, cx));
    });
    let other = pick(Some(remote("other")), window, &host, cx);
    in_window(window, cx, |window, cx| {
        assert!(other.read(cx).settings_open());
        assert!(other.read(cx).settings_focus.is_focused(window));
        other.update(cx, |view, cx| view.close_settings(window, cx));
        assert!(!other.read(cx).settings_open());
        assert!(other.read(cx).focus.is_focused(window));
    });
    let back = pick(None, window, &host, cx);
    in_window(window, cx, |window, cx| {
        assert_eq!(back.entity_id(), local.entity_id());
        assert!(!back.read(cx).settings_open());
        assert!(back.read(cx).focus.is_focused(window));
    });
}

#[gpui_kit::test]
fn switching_in_settings_keeps_each_hubs_page_until_back(cx: &mut TestAppContext) {
    use crate::settings::PageId;

    let (_dir, _runtime, window, host) = host(cx);
    let local = cx.read(|cx| host.read(cx).active());
    in_window(window, cx, |window, cx| {
        local.update(cx, |view, cx| view.open_settings_at(Some(PageId::Git), window, cx));
    });
    let other = pick(Some(remote("other")), window, &host, cx);
    cx.update(|cx| {
        other.update(cx, |view, cx| {
            assert!(view.settings_page(cx).unwrap().read(cx).is_none());
        });
    });
    let back = pick(None, window, &host, cx);
    in_window(window, cx, |window, cx| {
        back.update(cx, |view, cx| {
            assert_eq!(*view.settings_page(cx).unwrap().read(cx), Some(PageId::Git));
            view.close_settings(window, cx);
            view.open_settings(window, cx);
            assert!(view.settings_page(cx).unwrap().read(cx).is_none());
        });
    });
}

#[gpui_kit::test]
fn re_pairing_reuses_the_view_and_replaces_what_it_dials(cx: &mut TestAppContext) {
    let (_dir, _runtime, window, host) = host(cx);
    let first = pick(Some(remote("revoked")), window, &host, cx);
    first.update(cx, |view, _| view.error = Some("unsent work stays here".into()));
    pick(None, window, &host, cx);
    let renewed = pick(Some(remote("renewed")), window, &host, cx);
    assert_eq!(first.entity_id(), renewed.entity_id());
    cx.read(|cx| {
        assert_eq!(host.read(cx).views.len(), 2);
        let view = renewed.read(cx);
        assert_eq!(view.error.as_deref(), Some("unsent work stays here"));
        assert_eq!(view.hub.remote, Some(remote("renewed")), "it dials the hub as the new pairing says");
    });
}

#[gpui_kit::test]
fn an_old_credential_read_cannot_override_a_later_local_choice(cx: &mut TestAppContext) {
    let (_dir, _runtime, window, host) = host(cx);
    let intent = cx.update(begin_selection);
    pick(None, window, &host, cx);
    cx.update(|cx| window.update(cx, |_, window, cx| finish_selection(intent, remote("old"), window, cx)).unwrap());
    cx.read(|cx| assert!(host.read(cx).selected.is_none()));
}

#[gpui_kit::test]
fn hidden_hubs_leave_focus_and_dialogs_with_the_selected_hub(cx: &mut TestAppContext) {
    let (_dir, _runtime, window, host) = host(cx);
    let local = cx.read(|cx| host.read(cx).active());
    let other = pick(Some(remote("other")), window, &host, cx);
    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                local.update(cx, |view, cx| {
                    view.focus_what_shows(window, cx);
                    view.present(cx, |_, window, cx| {
                        look::open_dialog(window, cx, |_, _| look::dialog("Returned prompt"));
                    });
                });
                assert!(other.read(cx).focus.is_focused(window));
            })
            .unwrap();
    });
    cx.run_until_parked();
    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(!look::dialog_open(window, cx));
                assert!(other.read(cx).focus.is_focused(window));
            })
            .unwrap();
    });
    pick(None, window, &host, cx);
    cx.update(|cx| window.update(cx, |_, window, cx| assert!(look::dialog_open(window, cx))).unwrap());
}

#[gpui_kit::test]
fn background_hub_changes_notify_the_selected_hubs_view(cx: &mut TestAppContext) {
    let (_dir, _runtime, window, host) = host(cx);
    let local = cx.read(|cx| host.read(cx).active());
    let selected = pick(Some(remote("other")), window, &host, cx);
    let notified = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = notified.clone();
    cx.update(|cx| {
        cx.observe(&selected, move |_, _| {
            count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        })
        .detach();
    });
    cx.run_until_parked();
    notified.store(0, std::sync::atomic::Ordering::SeqCst);

    local.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();

    assert_eq!(notified.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[gpui_kit::test]
fn clicking_a_notification_of_a_hub_not_showing_switches_to_it(cx: &mut TestAppContext) {
    let (_dir, _runtime, window, host) = host(cx);
    let paired = pick(Some(remote("other")), window, &host, cx);
    let mut records = client_core::records::HubRecords::default();
    let sessions = vec![protocol::fixtures::session("a-chat")];
    records.apply_list(protocol::model::Records { sessions, ..Default::default() });
    paired.update(cx, |view, _| view.records = records.snapshot());
    pick(None, window, &host, cx);

    cx.update(|cx| {
        let response = gpui_kit::SystemNotificationResponse { tag: "roundhouse://chat/a-chat".into(), action_id: None };
        crate::app::notification_clicked(&response, cx);
    });

    assert_eq!(cx.read(|cx| host.read(cx).active()), paired);
}

#[test]
fn hub_source_with_direct_connects_to_in_process_test_hub() {
    use client_core::link::Connect as _;

    let test_hub = test_hub::TestHub::new();
    test_hub.project("signals");
    let dir = tempfile::tempdir().unwrap();
    let paths = protocol::paths::resolve(|name| match name {
        protocol::paths::ENV_HOME => Some(dir.path().join("home").display().to_string()),
        protocol::paths::ENV_WORKSPACES => Some(dir.path().join("workspaces").display().to_string()),
        _ => None,
    })
    .unwrap();
    let runtime = client_dial::ClientRuntime::new("test-client").unwrap();
    let mut source =
        HubSource::direct(runtime.handle().clone(), paths, protocol::Build::UNSTAMPED, test_hub.connector());

    let Ok((client, status)) = source.connect() else {
        panic!("direct connector reaches in-process test hub");
    };
    assert_eq!(status.expect("local direct hub returns HubStatus").hub_version, test_hub::BUILD);
    assert_eq!(client.records().unwrap().projects.len(), 1);
}

#[gpui_kit::test]
fn the_installed_version_only_belongs_to_the_hub_opened_at_launch(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(crate::app::Installed("1.2.3".into())));
    let (_dir, _runtime, window, host) = host(cx);
    let local = cx.read(|cx| host.read(cx).active());
    assert_eq!(cx.read(|cx| local.read(cx).progress.installed.clone()).as_deref(), Some("1.2.3"));
    let other = pick(Some(remote("other")), window, &host, cx);
    assert!(cx.read(|cx| other.read(cx).progress.installed.is_none()));
}

/// Wait for the test host's nonexistent local daemon attempt to stop before replacing its connection so the background
/// linker's `Stopped` transition cannot clear `caught_up` after `carry_on_to`.
fn carry_local_on_to(local: &Entity<AppView>, connection: &client_core::Connection, cx: &mut TestAppContext) {
    waiting::thread::wait("the local host's unused daemon link to stop", || {
        cx.read(|cx| matches!(local.read(cx).link.state(), client_core::link::LinkState::Stopped(_)))
    });
    local.update(cx, |view, _| view.linked.carry_on_to(connection));
}

#[gpui_kit::test]
fn quit_waits_for_a_background_hubs_dropped_rrpc_rename(cx: &mut TestAppContext) {
    use std::time::Duration;

    use crate::app::Quitting;

    cx.executor().allow_parking();
    let (_dir, _runtime, window, host) = host(cx);
    let local_hub = test_hub::TestHub::new();
    let workspace = local_hub.workspace(&local_hub.project("signals"), "ledger");
    let local_conn = local_hub.connector_with_seven_control()(&"desktop".into()).unwrap();
    let other_hub = test_hub::TestHub::new();
    let other_conn = other_hub.connector_with_seven_control()(&"desktop".into()).unwrap();

    let local = cx.read(|cx| host.read(cx).active());
    cx.update(|cx| crate::last_input::last_input_was(None, cx));
    carry_local_on_to(&local, &local_conn, cx);
    let activity = local_hub.wire().hold_next_seven_handler("Connection.set_activity");
    let other = pick(Some(remote("other")), window, &host, cx);
    other.update(cx, |view, _| view.linked.carry_on_to(&other_conn));

    waiting::thread::wait("background activity report", || activity.held() == 1);
    let rename = local_hub.wire().hold_next_seven_handler("Workspaces.rename");
    drop(local.update(cx, |view, _| view.linked.rename_workspace(workspace.clone(), "Background".into())));
    waiting::thread::wait("background rename", || rename.held() == 1);
    assert_eq!(local_hub.workspace_record(&workspace).title, None);
    assert!(cx.read(|cx| local.read(cx).linked.commands().finished().try_recv().is_ok()));

    cx.update(|cx| cx.set_global(crate::Timers { keeping: Duration::from_secs(60), ..crate::Timers::DEFAULT }));
    other.update(cx, AppView::quit);
    assert_eq!(local_hub.asked().command_drains(), 1);
    assert_eq!(other_hub.asked().command_drains(), 1);
    let tasks = cx.read(crate::app_tasks).unwrap();
    waiting::thread::wait("Quit to wait for the app's tasks", || {
        cx.run_until_parked();
        tasks.wait_started()
    });
    assert!(!tasks.is_empty());
    assert_eq!(
        cx.read(|cx| other.read(cx).quitting),
        Quitting::Waiting,
        "Quit must wait for the background hub's rename"
    );
    rename.let_go();

    waiting::thread::wait("quitting after background rename", || {
        cx.run_until_parked();
        cx.read(|cx| other.read(cx).quitting) == Quitting::Quit
    });
    assert_eq!(activity.held(), 1);
    assert_eq!(local_hub.workspace_record(&workspace).title.as_deref(), Some("Background"));
    activity.let_go();
}

#[gpui_kit::test]
fn expiring_the_quit_wait_releases_the_observer_and_leaves_the_rename_running(cx: &mut TestAppContext) {
    use std::time::Duration;

    use tokio::time::{advance, timeout};

    let (_dir, _runtime, _, host) = host(cx);
    let hub = test_hub::TestHub::new();
    let workspace = hub.workspace(&hub.project("signals"), "ledger");
    let connection = hub.connector_with_seven_control()(&"desktop".into()).unwrap();
    let local = cx.read(|cx| host.read(cx).active());
    let rename = hub.wire().hold_next_seven_handler("Workspaces.rename");
    carry_local_on_to(&local, &connection, cx);
    drop(local.update(cx, |view, _| view.linked.rename_workspace(workspace.clone(), "Kept".into())));
    waiting::thread::wait("held rename", || rename.held() == 1);

    // Only the app's waits run on this clock. The hub and its pending call keep their own runtime.
    let clock = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
    let quit = cx.update(|cx| {
        crate::runtime::install(clock.handle().clone(), crate::runtime::ShutdownDeadline::default(), cx);
        crate::app::native_quit(cx)
    });
    let tasks = cx.read(crate::app_tasks).unwrap();
    let deadline = cx.read(crate::shutdown_deadline).unwrap();
    clock.block_on(async {
        tokio::time::pause();
        let within = Duration::from_secs(5);
        let mut quit = std::pin::pin!(quit);
        assert!(timeout(Duration::ZERO, &mut quit).await.is_err());
        assert!(!tasks.is_empty());
        advance(deadline.saturating_duration_since(tokio::time::Instant::now().into_std())).await;
        timeout(within, quit).await.unwrap();
        timeout(within, tasks.wait()).await.expect("the drain observer must end at the deadline");
    });

    assert_eq!(rename.held(), 1);
    rename.let_go();
    waiting::thread::wait("the rename to commit", || hub.workspace_record(&workspace).title.as_deref() == Some("Kept"));
}
