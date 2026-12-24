use super::*;

struct Blank;

impl Render for Blank {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui_kit::Empty
    }
}

pub(super) fn app_looking_at(
    base: &str,
    key: UpdateFeedKey,
    installed: &VelopackLocatorConfig,
    cx: &mut TestAppContext,
) -> tempfile::TempDir {
    app_keeping(base, key, installed, ToKeep::oldest_at(None), cx)
}

pub(super) fn app_keeping(
    base: &str,
    key: UpdateFeedKey,
    installed: &VelopackLocatorConfig,
    workers: ToKeep,
    cx: &mut TestAppContext,
) -> tempfile::TempDir {
    // The look runs on the shared test runtime, against a real server.
    cx.executor().allow_parking();
    cx.add_window(|_, _| Blank);
    let state = tempfile::tempdir().unwrap();
    let out_of_reach = OutOfReach::in_dir(state.path());
    let handle = test_hub::block_on(async { tokio::runtime::Handle::current() });
    let ui = std::thread::current().id();
    let paths = installed.clone();
    let installation = worker::Installation::new(
        handle,
        update_feed::Sources::new(base),
        key,
        move || {
            assert_ne!(std::thread::current().id(), ui, "installation lookup ran on GPUI");
            Some(paths.clone())
        },
        workers,
        out_of_reach,
    );
    cx.update(|cx| {
        crate::settings::load(state.path(), cx);
        keep_up_to_date(installation, cx);
    });
    cx.run_until_parked();
    state
}

fn on_the_app_s_release(workers: Option<u32>) -> Heard {
    Heard { workers, hub: "0.1.5".to_owned() }
}

pub(super) fn ready_to_be(version: Option<&str>, cx: &mut TestAppContext) {
    crate::executor_waits::until(cx, LOOK_TIMEOUT, format!("{version:?} never got ready"), |cx| {
        cx.read(|cx| installs(cx).map(str::to_string)).as_deref() == version
    });
    assert_eq!(cx.read(|cx| ready(cx).map(str::to_string)).as_deref(), version, "what the card says");
}

fn check(cx: &mut TestAppContext) {
    cx.update(check_now);
    answered_by_the_look(cx);
}

pub(super) fn answered_by_the_look(cx: &mut TestAppContext) {
    crate::executor_waits::until(cx, LOOK_TIMEOUT, "no answer", |cx| !cx.read(checking));
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt(), "the sidebar answers, never an alert");
}

#[gpui_kit::test]
fn a_background_download_keeps_its_progress_when_asked_to_check_again(cx: &mut TestAppContext) {
    let (_dir, installed) = installed();
    let pair = key_pair();
    let package = b"0.1.6, packaged".as_slice();
    let (held, release) = Reply::file(package).held_after(5);
    let server = publish(&[("0.1.6", package, held)], &pair);
    let _state = app_looking_at(&server.base, public(&pair), &installed, cx);
    let third = |cx: &gpui_kit::App| said(cx) == Some(Said::Download(Download::Percent(33)));
    crate::executor_waits::until(cx, LOOK_TIMEOUT, "the first third never showed", |cx| cx.read(third));
    assert!(!cx.read(checking));
    assert!(cx.read(|cx| ready(cx).is_none()));

    cx.update(check_now);
    assert!(cx.read(third));
    release.now();

    ready_to_be(Some("0.1.6"), cx);
    assert!(cx.read(|cx| said(cx).is_none()));
}

#[gpui_kit::test]
fn a_bad_checksum_replaces_progress_with_the_refusal(cx: &mut TestAppContext) {
    let (_dir, installed) = installed();
    let pair = key_pair();
    let (held, release) = Reply::file("changed").held_after(0);
    let server = publish(&[("0.1.6", b"package", held)], &pair);
    let _state = app_looking_at(&server.base, public(&pair), &installed, cx);
    cx.update(check_now);
    crate::executor_waits::until(cx, LOOK_TIMEOUT, "the download never started", |cx| {
        cx.read(|cx| said(cx) == Some(Said::Download(Download::Percent(0))))
    });

    release.now();
    answered_by_the_look(cx);

    assert!(cx.read(|cx| matches!(said(cx), Some(Said::Problem(p)) if p.kind == Kind::Refused(Refusal::NotAsListed))));
    assert!(cx.read(|cx| ready(cx).is_none()));
}

#[gpui_kit::test]
fn checking_looks_again_and_answers_with_the_updates_card(cx: &mut TestAppContext) {
    let (_dir, installed) = installed();
    let pair = key_pair();
    let new = b"0.1.6, packaged".as_slice();
    let server = publish(&[("0.1.6", new, Reply::file(new))], &pair);
    let _state = app_looking_at(&server.base, public(&pair), &installed, cx);
    check(cx);
    let looks_before = feeds_read(&server);

    cx.update(check_now);
    assert!(cx.read(checking));
    answered_by_the_look(cx);

    assert_eq!(cx.read(|cx| ready(cx).map(str::to_string)).as_deref(), Some("0.1.6"));
    assert_eq!(cx.read(answered), None);
    assert!(feeds_read(&server) > looks_before);
}

#[gpui_kit::test]
fn checking_says_its_up_to_date_for_a_few_seconds(cx: &mut TestAppContext) {
    let (_dir, installed) = installed();
    let pair = key_pair();
    let server = publish(&[("0.1.5", b"", Reply::file(""))], &pair);
    let _state = app_looking_at(&server.base, public(&pair), &installed, cx);

    check(cx);

    assert_eq!(cx.read(answered), Some(Answer::UpToDate));
    cx.executor().advance_clock(answer::SHOWN_FOR);
    assert_eq!(cx.read(answered), None);
}

/// Each answer is shown for its own few seconds, even when the one before hasn't gone yet.
#[gpui_kit::test]
fn checking_again_shows_the_new_answer_for_as_long(cx: &mut TestAppContext) {
    let (_dir, installed) = installed();
    let pair = key_pair();
    let server = publish(&[("0.1.5", b"", Reply::file(""))], &pair);
    let _state = app_looking_at(&server.base, public(&pair), &installed, cx);
    check(cx);
    cx.executor().advance_clock(answer::SHOWN_FOR / 2);

    check(cx);
    cx.executor().advance_clock(answer::SHOWN_FOR * 3 / 4);

    assert_eq!(cx.read(answered), Some(Answer::UpToDate));
}

/// The sidebar waits a day before it says so, but someone who asked hears at once.
#[gpui_kit::test]
fn checking_shows_at_once_that_the_update_server_is_out_of_reach(cx: &mut TestAppContext) {
    let (_dir, installed) = installed();
    let _state = app_looking_at(NOWHERE, public(&key_pair()), &installed, cx);

    check(cx);

    assert_eq!(cx.read(|cx| problem_shown(cx).map(|p| p.kind)), Some(Kind::Unreachable));
    assert_eq!(cx.read(answered), None);
}

/// It writes the note beside that and renames it into place, so a test that waits for it reads all of it.
fn updater_that_notes(installed: &VelopackLocatorConfig) -> std::path::PathBuf {
    let noted = installed.RootAppDir.with_file_name("asked");
    let script = format!("#!/bin/sh\necho \"$@\" > '{0}.part' && mv '{0}.part' '{0}'\n", noted.display());
    process::testing::write_program(&installed.UpdateExePath, script).unwrap();
    noted
}

fn with_an_update_ready(installed: &VelopackLocatorConfig, cx: &mut TestAppContext) -> (Server, tempfile::TempDir) {
    let pair = key_pair();
    let new = b"0.1.6, packaged".as_slice();
    let server = publish(&[("0.1.6", new, Reply::file(new))], &pair);
    let state = app_looking_at(&server.base, public(&pair), installed, cx);
    check(cx);
    assert_eq!(cx.read(|cx| ready(cx).map(str::to_string)).as_deref(), Some("0.1.6"));
    (server, state)
}

#[gpui_kit::test]
fn restarting_to_update_has_velopack_install_it_and_open_the_app_again(cx: &mut TestAppContext) {
    let (_dir, installed) = installed();
    let noted = updater_that_notes(&installed);
    let _app = with_an_update_ready(&installed, cx);

    cx.update(|cx| install(Relaunch::Desktop, cx));

    waiting::thread::until(LOOK_TIMEOUT, "the updater wasn't started", || noted.exists());
    let asked = std::fs::read_to_string(&noted).unwrap();
    assert!(asked.starts_with("apply "), "{asked}");
    assert!(asked.contains(&format!("--waitPid {}", std::process::id())), "{asked}");
    assert!(!asked.contains("--norestart"), "{asked}");
    assert!(!asked.contains(HUB_ONLY), "{asked}");
}

#[gpui_kit::test]
fn quitting_relaunches_only_the_hub(cx: &mut TestAppContext) {
    let (_home, _runtime, _, host) = crate::app::hubs::tests::host(cx);
    let view = cx.read(|cx| host.read(cx).active());
    let hub = test_hub::TestHub::builder().build_info(test_hub::HubBuild::on_demand()).build();
    let asked = hub.asked();
    view.update(cx, |view, _| view.hub = view.hub.clone().with_direct(hub.connector_with_seven()));
    let (_dir, installed) = installed();
    let noted = updater_that_notes(&installed);
    let _app = with_an_update_ready(&installed, cx);

    // The test executor runs the blocking wait for exit on this thread.
    std::thread::scope(|scope| {
        scope.spawn(|| {
            // The client counts Hub.restart before sending it. Dropping the hub then can make it refuse the call.
            test_hub::block_on(waiting::task::for_signal("the hub's shutdown signal", hub.hub().shutdown_requested()));
            assert!(!noted.exists());
            drop(hub);
        });
        view.update(cx, crate::app::AppView::quit);
        crate::executor_waits::until(cx, LOOK_TIMEOUT, "the updater wasn't started", |_| noted.exists());
    });
    assert_eq!(asked.count("Hub.restart"), 1);
    let asked = std::fs::read_to_string(&noted).unwrap();
    assert!(asked.contains(&format!("--waitPid {}", std::process::id())), "{asked}");
    assert!(asked.contains(&format!("-- {HUB_ONLY}")), "{asked}");
    assert!(!asked.contains("--norestart"), "{asked}");
}

#[gpui_kit::test]
fn stop_hub_and_quit_installs_without_relaunching(cx: &mut TestAppContext) {
    let (_dir, installed) = installed();
    let noted = updater_that_notes(&installed);
    let _app = with_an_update_ready(&installed, cx);

    assert!(cx.update(|cx| install(Relaunch::None, cx)));
    waiting::thread::until(LOOK_TIMEOUT, "the updater wasn't started", || noted.exists());
    let asked = std::fs::read_to_string(&noted).unwrap();
    assert!(asked.contains("--norestart"), "{asked}");
    assert!(!asked.contains(HUB_ONLY), "{asked}");
}

#[gpui_kit::test]
fn after_restarting_to_update_quitting_has_nothing_to_install(cx: &mut TestAppContext) {
    let (_dir, installed) = installed();
    let _noted = updater_that_notes(&installed);
    let _app = with_an_update_ready(&installed, cx);

    cx.update(|cx| install(Relaunch::Desktop, cx));

    assert!(cx.read(|cx| apply(Relaunch::None, cx)).is_none(), "quitting would hand it to a second updater");
    assert!(cx.read(|cx| ready(cx).is_none()), "the card goes as the app does");
}

#[gpui_kit::test]
fn an_update_that_cant_install_says_so_and_stays_ready(cx: &mut TestAppContext) {
    // The stand-in for Velopack's updater is an empty file, which can't be run.
    let (_dir, installed) = installed();
    let _app = with_an_update_ready(&installed, cx);

    cx.update(|cx| install(Relaunch::Desktop, cx));

    assert_eq!(cx.read(|cx| problem_shown(cx).map(|p| p.kind)), Some(Kind::Failed(Step::Install)));
    assert_eq!(cx.read(|cx| ready(cx).map(str::to_string)).as_deref(), Some("0.1.6"));
}

/// Should it come to keep older workers again, it drops the update at once, before the look that finds it can't keep
/// them.
#[gpui_kit::test]
fn the_update_ready_is_the_newest_whose_hub_speaks_the_workers_to_keep(cx: &mut TestAppContext) {
    let (_dir, installed) = installed();
    let pair = key_pair();
    let (before, after) = (b"0.1.6, packaged".as_slice(), b"0.1.7, packaged".as_slice());
    let server = publish_speaking(
        &[
            ("0.1.6", before, Reply::file(before), Some(Versions { oldest: 3, newest: 4 })),
            ("0.1.7", after, Reply::file(after), Some(Versions { oldest: 4, newest: 5 })),
        ],
        &pair,
    );
    let _state = app_keeping(&server.base, public(&pair), &installed, ToKeep::oldest_at(Some(3)), cx);
    ready_to_be(Some("0.1.6"), cx);

    cx.update(|cx| keep(on_the_app_s_release(Some(4)), cx));
    ready_to_be(Some("0.1.7"), cx);

    cx.update(|cx| keep(on_the_app_s_release(Some(2)), cx));
    assert_eq!(cx.read(|cx| installs(cx).map(str::to_string)), None, "before the look");
    ready_to_be(None, cx);
}

/// A look reads which workers to keep as it reads the feed, so a change while it downloads has it followed by another
/// at once, though it takes the asks that came while it ran as answered.
#[gpui_kit::test]
fn workers_to_keep_that_change_during_a_look_are_looked_for_again_at_once(cx: &mut TestAppContext) {
    let (_dir, installed) = installed();
    let pair = key_pair();
    let (before, after) = (b"0.1.6, packaged".as_slice(), b"0.1.7, packaged".as_slice());
    let (held, release) = Reply::file(before).held_after(0);
    let server = publish_speaking(
        &[
            ("0.1.6", before, held, Some(Versions { oldest: 3, newest: 4 })),
            ("0.1.7", after, Reply::file(after), Some(Versions { oldest: 4, newest: 5 })),
        ],
        &pair,
    );
    let _state = app_keeping(&server.base, public(&pair), &installed, ToKeep::oldest_at(Some(3)), cx);
    waiting::thread::until(LOOK_TIMEOUT, "the first look never downloaded 0.1.6", || {
        server.asked().contains(&package_path("0.1.6"))
    });

    cx.update(|cx| keep(on_the_app_s_release(Some(4)), cx));
    release.now();

    ready_to_be(Some("0.1.7"), cx);
}

#[gpui_kit::test]
fn a_download_that_no_longer_supports_running_workers_stays_unavailable_if_the_recheck_fails(cx: &mut TestAppContext) {
    let (_dir, installed) = installed();
    let pair = key_pair();
    let package = b"0.1.6, packaged";
    let (held, release) = Reply::file(package.as_slice()).held_after(0);
    let asset = looks::asset("0.1.6", package, Some(Versions { oldest: 4, newest: 5 }));
    let (feed, signature) = looks::channel(&pair, &[asset]);
    let server = serve(vec![
        (looks::CHANNEL.into(), vec![Reply::file(feed), Reply::page_with("404 Not Found", "")]),
        (format!("{}.sig", looks::CHANNEL), vec![Reply::file(signature)]),
        (package_path("0.1.6"), vec![held]),
    ])
    .unwrap();
    let _state = app_keeping(&server.base, public(&pair), &installed, ToKeep::oldest_at(Some(4)), cx);
    crate::executor_waits::until(cx, LOOK_TIMEOUT, "the download never started", |cx| {
        cx.read(|cx| matches!(said(cx), Some(Said::Download(_))))
    });
    cx.update(|cx| {
        keep(on_the_app_s_release(Some(3)), cx);
        check_now(cx);
    });
    release.now();
    answered_by_the_look(cx);
    assert_eq!(feeds_read(&server), 2);
    assert_eq!(cx.read(|cx| problem_shown(cx).map(|p| p.kind)), Some(Kind::Unreachable));
    assert!(cx.read(|cx| installs(cx).is_none() && ready(cx).is_none()));
}
