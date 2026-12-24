use super::app::{answered_by_the_look, app_keeping, app_looking_at, ready_to_be};
use super::*;
use crate::settings;

const STABLE: &str = "channels/stable/macos-arm64.json";
const EDGE: &str = "channels/edge/macos-arm64.json";
const PACKAGE: &[u8] = b"Edge package";

fn channels(pair: &Ed25519KeyPair, stable: &str, edge: Reply) -> Server {
    let (older, signature) = looks::channel(pair, &[looks::asset(stable, b"Stable package", None)]);
    let (newer, signed) = looks::channel(pair, &[looks::asset("0.1.8", PACKAGE, None)]);
    serve(vec![
        (STABLE.to_string(), vec![Reply::file(older)]),
        (format!("{STABLE}.sig"), vec![Reply::file(signature)]),
        (EDGE.to_string(), vec![Reply::file(newer)]),
        (format!("{EDGE}.sig"), vec![Reply::file(signed)]),
        (package_path(stable), vec![Reply::file("Stable package")]),
        (package_path("0.1.8"), vec![edge]),
    ])
    .unwrap()
}

fn saved_edge(cx: &mut TestAppContext) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("settings.json"), r#"{"update_channel":"edge"}"#).unwrap();
    cx.update(|cx| settings::load(dir.path(), cx));
    dir
}

#[gpui_kit::test]
fn the_first_check_uses_the_saved_channel_and_switching_drops_the_ready_update_before_quit(cx: &mut TestAppContext) {
    let (_dir, installed) = installed();
    let pair = key_pair();
    let server = channels(&pair, "0.1.4", Reply::file(PACKAGE));
    let settings_dir = saved_edge(cx);
    let _state = app_looking_at(&server.base, public(&pair), &installed, cx);
    ready_to_be(Some("0.1.8"), cx);
    assert_eq!(server.asked()[0], EDGE);
    assert!(cx.read(checked_at).is_some());

    cx.update(|cx| {
        switch_channel(Channel::Stable, cx);
        assert_eq!(channel(cx), Channel::Stable);
        assert!(checking(cx));
        assert!(checked_at(cx).is_none());
        assert!(ready(cx).is_none());
        assert!(apply(Relaunch::None, cx).is_none());
    });
    answered_by_the_look(cx);

    for saved in cx.update(crate::saving::all_saved) {
        saved.recv_timeout(waiting::LIMIT).unwrap();
    }
    let saved: settings::Settings =
        client_core::this_device::read_json(&settings_dir.path().join("settings.json")).unwrap().unwrap();
    assert_eq!(saved.update_channel, Channel::Stable);
    assert!(cx.read(ahead_of_stable));
    assert!(cx.read(checked_at).is_some());
    assert!(cx.read(|cx| installs(cx).is_none()));
    assert!(!server.asked().contains(&package_path("0.1.4")));
    cx.update(|cx| switch_channel(Channel::Edge, cx));
    assert!(!cx.read(ahead_of_stable));
    ready_to_be(Some("0.1.8"), cx);
}

#[gpui_kit::test]
fn stable_checks_during_an_edge_download_and_ignores_its_late_progress(cx: &mut TestAppContext) {
    let (_dir, installed) = installed();
    let pair = key_pair();
    let (held, release) = Reply::file(PACKAGE).held_after(0);
    let server = channels(&pair, "0.1.5", held);
    let _settings = saved_edge(cx);
    let _state = app_looking_at(&server.base, public(&pair), &installed, cx);
    crate::executor_waits::until(cx, LOOK_TIMEOUT, "no Edge download", |cx| {
        cx.read(|cx| matches!(said(cx), Some(Said::Download(_))))
    });

    cx.update(|cx| switch_channel(Channel::Stable, cx));
    assert!(cx.read(|cx| said(cx) == Some(Said::Checking)));
    answered_by_the_look(cx);
    assert_eq!(cx.read(answered), Some(Answer::UpToDate));
    let checked = cx.read(checked_at).unwrap();
    release.now();
    waiting::thread::until(LOOK_TIMEOUT, "the Edge package never finished", || {
        installed.PackagesDir.join(looks::package_name("0.1.8")).exists()
    });
    cx.run_until_parked();

    assert_eq!(cx.read(checked_at), Some(checked));
    assert!(!cx.read(ahead_of_stable));
    assert!(cx.read(|cx| said(cx) == Some(Said::Answer(Answer::UpToDate))));
    assert!(cx.read(|cx| installs(cx).is_none()));
}

#[gpui_kit::test]
fn switching_keeps_the_worker_floor_and_reports_a_missing_feed(cx: &mut TestAppContext) {
    let (_dir, installed) = installed();
    let pair = key_pair();
    let server = publish_speaking(
        &[
            ("0.1.6", b"step", Reply::file("step"), Some(Versions { oldest: 3, newest: 4 })),
            ("0.1.7", b"later", Reply::file("later"), Some(Versions { oldest: 4, newest: 5 })),
        ],
        &pair,
    );
    let _state = app_keeping(&server.base, public(&pair), &installed, ToKeep::oldest_at(Some(3)), cx);
    assert_eq!(cx.read(channel), Channel::Stable);
    ready_to_be(Some("0.1.6"), cx);

    cx.update(|cx| switch_channel(Channel::Edge, cx));
    answered_by_the_look(cx);

    assert_eq!(cx.read(|cx| problem_shown(cx).map(|p| p.kind)), Some(Kind::Unreachable));
    assert!(cx.read(checked_at).is_none());
    assert!(cx.read(|cx| installs(cx).is_none()));
    cx.update(|cx| switch_channel(Channel::Stable, cx));
    ready_to_be(Some("0.1.6"), cx);
    assert!(cx.read(|cx| problem_shown(cx).is_none()));
    assert!(!server.asked().contains(&package_path("0.1.7")));
}

#[gpui_kit::test]
fn switching_to_another_download_waits_for_the_packages_directory_and_offers_only_the_new_choice(
    cx: &mut TestAppContext,
) {
    let (_dir, installed) = installed();
    let pair = key_pair();
    let (held, release) = Reply::file(PACKAGE).held_after(0);
    let server = channels(&pair, "0.1.6", held);
    let _settings = saved_edge(cx);
    let _state = app_looking_at(&server.base, public(&pair), &installed, cx);
    crate::executor_waits::until(cx, LOOK_TIMEOUT, "no Edge download", |cx| {
        cx.read(|cx| matches!(said(cx), Some(Said::Download(_))))
    });

    cx.update(|cx| switch_channel(Channel::Stable, cx));
    crate::executor_waits::until(cx, LOOK_TIMEOUT, "no Stable check", |_| {
        server.asked().contains(&format!("{STABLE}.sig"))
    });
    release.now();
    answered_by_the_look(cx);

    assert!(cx.read(|cx| problem_shown(cx).is_none()));
    ready_to_be(Some("0.1.6"), cx);
}

#[gpui_kit::test]
fn a_switch_that_cannot_open_the_installation_leaves_nothing_ready(cx: &mut TestAppContext) {
    let (_dir, installed) = installed();
    let pair = key_pair();
    let server = channels(&pair, "0.1.6", Reply::file(PACKAGE));
    let _state = app_looking_at(&server.base, public(&pair), &installed, cx);
    ready_to_be(Some("0.1.6"), cx);
    std::fs::remove_file(&installed.ManifestPath).unwrap();

    cx.update(|cx| {
        switch_channel(Channel::Edge, cx);
        assert!(checking(cx));
        assert!(installs(cx).is_none());
    });
    answered_by_the_look(cx);

    assert_eq!(cx.read(|cx| problem_shown(cx).map(|problem| problem.kind)), Some(Kind::Failed(Step::Check)));
    assert!(cx.read(|cx| own_update(cx) == OwnUpdate::Never));
    assert!(!server.asked().iter().any(|path| path == EDGE));
}

#[gpui_kit::test]
fn a_build_without_a_manifest_answers_an_immediate_check_without_reporting_an_error(cx: &mut TestAppContext) {
    let (_dir, installed) = installed();
    std::fs::remove_file(&installed.ManifestPath).unwrap();
    let _state = app_looking_at(NOWHERE, public(&key_pair()), &installed, cx);

    cx.update(check_now);
    answered_by_the_look(cx);

    assert!(cx.read(|cx| own_update(cx) == OwnUpdate::Never));
    assert_eq!(cx.read(answered), Some(Answer::NotUpdating));
    assert!(cx.read(|cx| problem_shown(cx).is_none()));
}
