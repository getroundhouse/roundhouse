//! Nothing is really downloaded: what's missing comes from nowhere, so a download that starts fails at once.

#![cfg(test)]

use std::sync::Arc;

use client_core::fake_hub::World;
use dictation::empty_model::{self, HALF, MODEL};
use dictation::fake::FakeEngine;
use dictation::{DoesntRunHere, Readiness, RunsHere, Setup};
use gpui_kit::{BackGesturePhase, TestAppContext};
use models::ModelFile;

use crate::support::{FakeHub, Phone, id};

const WAIT_FOR_WIFI: &str = "action-sheet-cancel";

fn settings_with<'a>(
    cx: &'a mut TestAppContext,
    here: &[ModelFile],
    network: &mobile::Told,
) -> (FakeHub, Phone<'a>, tempfile::TempDir) {
    on_a_phone_that(cx, here, Ok(()), network)
}

fn on_a_phone_that<'a>(
    cx: &'a mut TestAppContext,
    here: &[ModelFile],
    runs_here: Result<(), DoesntRunHere>,
    network: &mobile::Told,
) -> (FakeHub, Phone<'a>, tempfile::TempDir) {
    let (hub, mut phone) = Phone::on_a_fake_hub(cx, World::default());
    phone.wait("the app to connect", |phone| phone.is_connected());
    let dir = tempfile::tempdir().unwrap();
    let models = dir.path().join("models");
    empty_model::put(&models, here).unwrap();
    let load: dictation::Load = Arc::new(|_| Ok(Box::new(FakeEngine::new(&[])) as Box<dyn dictation::Engine>));
    let setup = Setup { files: MODEL, dir: models, from: String::new(), load, runs_here: RunsHere::Known(runs_here) };
    let network = Arc::new(network.clone());
    phone.cx.update(|cx| mobile::use_model(setup, network, cx));
    phone.tap(id("settings"));
    (hub, phone, dir)
}

fn choose(phone: &mut Phone<'_>, choice: &str) {
    phone.tap(id(mobile::DICTATION));
    phone.choose(choice);
}

fn readiness(phone: &Phone<'_>) -> Readiness {
    phone.cx.update(|cx| mobile::readiness(cx))
}

fn waiting(phone: &Phone<'_>) -> bool {
    phone.cx.update(|cx| mobile::is_waiting(cx))
}

fn downloading(phone: &Phone<'_>) -> bool {
    matches!(readiness(phone), Readiness::Downloading | Readiness::Failed(_))
}

#[gpui_kit::test]
fn on_mobile_data_on_asks_first_and_waiting_for_wifi_downloads_once_the_phone_is_on_it(cx: &mut TestAppContext) {
    let network = mobile::Told::on_wifi();
    network.set_on_mobile_data(true);
    let (_hub, mut phone, _dir) = settings_with(cx, &[HALF], &network);

    choose(&mut phone, "On");
    phone.wait("it to ask whether to download now", |phone| phone.has("action-sheet"));
    assert!(!phone.swipe_back(BackGesturePhase::Committed), "Settings, under the sheet, takes no swipe");
    phone.tap(id(WAIT_FOR_WIFI));
    assert!(!phone.has("action-sheet"));
    assert!(phone.swipe_back(BackGesturePhase::Cancelled), "which it takes once the sheet's gone");
    assert!(waiting(&phone), "it's on, and waits");
    assert!(phone.has(mobile::DOWNLOAD_ON_MOBILE_DATA), "with the button that downloads it anyway");

    network.set_on_mobile_data(false);
    phone.wait("the download to start on Wi-Fi", |phone| !waiting(phone) && downloading(phone));
}

#[gpui_kit::test]
fn download_now_downloads_on_mobile_data_until_dictation_is_off_when_on_asks_again(cx: &mut TestAppContext) {
    let network = mobile::Told::on_wifi();
    network.set_on_mobile_data(true);
    let (_hub, mut phone, _dir) = settings_with(cx, &[HALF], &network);

    choose(&mut phone, "On");
    phone.wait("it to ask whether to download now", |phone| phone.has("action-sheet"));
    phone.tap(id("download-now"));
    phone.wait("the download to start on mobile data", |phone| !waiting(phone) && downloading(phone));

    choose(&mut phone, "Off");
    phone.wait("it to stop", |phone| matches!(readiness(phone), Readiness::Off));
    choose(&mut phone, "On");
    phone.wait("it to ask again", |phone| phone.has("action-sheet"));
}

#[gpui_kit::test]
fn with_the_model_here_on_needs_no_network_and_asks_nothing(cx: &mut TestAppContext) {
    let network = mobile::Told::on_wifi();
    network.set_on_mobile_data(true);
    let (_hub, mut phone, _dir) = settings_with(cx, MODEL.files, &network);

    choose(&mut phone, "On");
    phone.wait("it to be ready", |phone| matches!(readiness(phone), Readiness::Ready));
    assert!(!phone.has("action-sheet"));
}

#[gpui_kit::test]
fn moving_to_mobile_data_once_its_on_lets_go_and_waits_for_wifi_again(cx: &mut TestAppContext) {
    let network = mobile::Told::on_wifi();
    let (_hub, mut phone, _dir) = settings_with(cx, &[HALF], &network);

    choose(&mut phone, "On");
    phone.wait("the download to start on Wi-Fi", |phone| downloading(phone));
    network.set_on_mobile_data(true);
    phone.wait("it to wait for Wi-Fi again", |phone| waiting(phone));
    assert!(phone.has(mobile::DOWNLOAD_ON_MOBILE_DATA));
}

#[gpui_kit::test]
fn a_phone_that_cant_run_the_model_never_asks_to_download_it(cx: &mut TestAppContext) {
    let network = mobile::Told::on_wifi();
    network.set_on_mobile_data(true);
    let (_hub, mut phone, _dir) = on_a_phone_that(cx, &[], Err(DoesntRunHere::TooLittleMemory), &network);

    choose(&mut phone, "On");
    phone.wait("it to say it can't run here", |phone| matches!(readiness(phone), Readiness::DoesntRunHere(_)));
    assert!(!phone.has("action-sheet"));
    assert!(!waiting(&phone));
}
