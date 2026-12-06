use super::*;
use crate::app::{AppView, HubSource, PairedHub};
use gpui_kit::{AnyWindowHandle, TestAppContext};
use gpui_kit::{AppContext as _, Entity};

/// The one hub the tests pair with. `link` names its relay, which is what tells one pairing of it from another.
pub(in crate::app) fn remote(link: &str) -> PairedHub {
    PairedHub {
        hub_name: "Test Mac".into(),
        hub_key: "ab".repeat(32).into(),
        relay: Some(format!("https://{link}.example/")),
        direct: Vec::new(),
    }
}

/// Each view stops listening to its link before the scheduler runs, so what the link does on its own thread changes
/// nothing here.
pub(in crate::app) fn host(cx: &mut TestAppContext) -> (tempfile::TempDir, AnyWindowHandle, Entity<Hubs>) {
    let dir = tempfile::tempdir().unwrap();
    let paths = protocol::paths::resolve(|name| match name {
        protocol::paths::ENV_HOME => Some(dir.path().join("data").display().to_string()),
        protocol::paths::ENV_WORKSPACES => Some(dir.path().join("workspaces").display().to_string()),
        _ => None,
    })
    .unwrap();
    let source = HubSource {
        remote: None,
        daemon: local_hub::Daemon::in_place(dir.path().join("unused")),
        paths,
        build_number: None,
        build_version: "test",
        stopped: crate::app::Stopped::default(),
    };
    let (window, host) = cx.update(|cx| {
        gpui_kit::init(cx);
        look::apply(cx);
        dictation_ui::install(crate::dictating::source(), cx);
        crate::dictating::start(&source.paths.data_dir, source.build_version, cx);
        let (window, host) = gpui_kit::open_window(gpui_kit::WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| Hubs::new(source, None, window, cx))
        })
        .unwrap();
        host.read(cx).active().update(cx, |view, _| view.following = None);
        (window, host)
    });
    (dir, window, host)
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

#[gpui_kit::test]
fn re_pairing_reuses_the_view_and_replaces_what_it_dials(cx: &mut TestAppContext) {
    let (_dir, window, host) = host(cx);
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
    let (_dir, window, host) = host(cx);
    let intent = cx.update(begin_selection);
    pick(None, window, &host, cx);
    cx.update(|cx| window.update(cx, |_, window, cx| finish_selection(intent, remote("old"), window, cx)).unwrap());
    cx.read(|cx| assert!(host.read(cx).selected.is_none()));
}

#[gpui_kit::test]
fn hidden_hubs_leave_focus_and_dialogs_with_the_selected_hub(cx: &mut TestAppContext) {
    let (_dir, window, host) = host(cx);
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
    let (_dir, window, host) = host(cx);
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

/// Each hub's view stays while the window does, with what it showed. A hub first chosen since the app opened shows the
/// one remembered for it, as `a_hub_first_chosen_since_the_app_opened_shows_the_workspace_remembered_for_it` says.
#[spec_link::spec(
    "sidebar.md",
    "the-hub-switcher-sits-above-home-create-and-search-in-the-same-top-block",
    unconfirmed
)]
#[spec_link::spec(
    "sidebar.md",
    "the-hub-switcher-sits-above-home-create-and-search-in-the-same-top-block",
    unconfirmed
)]
#[spec_link::spec(
    "sidebar.md",
    "the-hub-switcher-sits-above-home-create-and-search-in-the-same-top-block",
    unconfirmed
)]
#[gpui_kit::test]
fn choosing_a_hub_again_shows_the_workspace_last_selected_on_it(cx: &mut TestAppContext) {
    let (_dir, window, host) = host(cx);
    let local = cx.read(|cx| host.read(cx).active());
    local.update(cx, |view, _| view.selection.choose("here".into()));
    let other = pick(Some(remote("other")), window, &host, cx);
    other.update(cx, |view, _| view.selection.choose("there".into()));

    let back = pick(None, window, &host, cx);
    let selected = |view: &Entity<AppView>, cx: &mut TestAppContext| cx.read(|cx| view.read(cx).selected().cloned());

    assert_eq!(selected(&back, cx), Some("here".into()));
    let other_again = pick(Some(remote("other")), window, &host, cx);
    assert_eq!(selected(&other_again, cx), Some("there".into()));
}

/// One chosen again while the window stays open shows what its view still holds, as
/// `choosing_a_hub_again_shows_the_workspace_last_selected_on_it` says.
#[spec_link::spec(
    "window/opening.md",
    "for-each-hub-the-app-remembers-on-this-mac-which-workspace-was-last-selected-as-it-remembers-where-the-window-was"
)]
#[gpui_kit::test]
fn a_hub_first_chosen_since_the_app_opened_shows_the_workspace_remembered_for_it(cx: &mut TestAppContext) {
    let (_dir, window, host) = host(cx);
    let other = remote("other");
    cx.update(|cx| {
        let data_dir = host.read(cx).active().read(cx).hub.paths.data_dir.clone();
        crate::preferences::load(crate::window_place::Opens::WhereItWasLeft, &data_dir, cx);
        crate::preferences::left_on(Some(&other.hub_key), &"there".into(), cx);
    });
    let mut held = client_core::records::HubRecords::default();
    let workspaces = vec![protocol::fixtures::workspace("first"), protocol::fixtures::workspace("there")];
    held.apply_list(protocol::model::Records { workspaces, ..protocol::model::Records::default() });

    let view = pick(Some(other), window, &host, cx);
    view.update(cx, |view, cx| {
        view.records = held.snapshot();
        view.select_a_fall_back(cx);
    });

    assert_eq!(cx.read(|cx| view.read(cx).selected().cloned()), Some("there".into()));
}
