#![cfg(test)]

use std::sync::Arc;
use std::time::Duration;

use client_ui::recordings::Recordings;
use dictation::empty_model::{self, MODEL};
use dictation::fake::FakeEngine;
use dictation::{Readiness, Setup};
use gpui_kit::TestAppContext;
use protocol::model::Workspace;
use test_hub::TestHub;

use super::{Phone, a_workspace};

pub(crate) const SCRIPT: &[&str] = &["fix", "the", "flaky", "test", "in", "hub"];

/// Gives `phone` dictation's model, which hears as `engine` does, in the directory this returns.
fn with_the_model(phone: &Phone<'_>, engine: &FakeEngine) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let models = dir.path().join("models");
    empty_model::put(&models, MODEL.files).unwrap();
    let engine = engine.clone();
    let load: dictation::Load = Arc::new(move |_| Ok(Box::new(engine.clone()) as Box<dyn dictation::Engine>));
    let runs_here = dictation::RunsHere::Known(Ok(()));
    let setup = Setup { files: MODEL, dir: models, from: String::new(), load, runs_here };
    phone.cx.update(|cx| mobile::use_model(dir.path(), setup, Arc::new(mobile::Told::on_wifi()), cx));
    dir
}

/// A hub with a workspace, and the phone on it with dictation's model.
pub(crate) fn on_a_hub<'a>(
    cx: &'a mut TestAppContext,
    hub: &TestHub,
    engine: &FakeEngine,
) -> (Workspace, Phone<'a>, tempfile::TempDir) {
    let workspace = a_workspace(hub);
    let phone = Phone::open_on(cx, hub);
    let dir = with_the_model(&phone, engine);
    (workspace, phone, dir)
}

pub(crate) fn ready(phone: &Phone<'_>) -> bool {
    phone.cx.update(|cx| matches!(mobile::readiness(cx), Readiness::Ready))
}

pub(crate) fn say(phone: &Phone<'_>, engine: &FakeEngine, said: &str) {
    let audio = engine.saying(said);
    phone.cx.update(|cx| dictation_ui::hear(&audio, cx));
}

pub(crate) fn written(phone: &Phone<'_>) {
    let saved = phone.cx.update(|cx| cx.global::<Recordings>().written());
    let result = saved.recv_timeout(Duration::from_secs(10));
    assert!(!matches!(result, Err(flume::RecvTimeoutError::Timeout)), "still writing");
}
