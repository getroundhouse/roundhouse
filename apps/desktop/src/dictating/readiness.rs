//! Each recording belongs to its field attachment, which ends it when the field goes, so the model keeps none.

use std::path::{Path, PathBuf};

use client_core::this_device::Choice;
use client_ui::dictation_model::{self, dictating};
use dictation::{Model, Readiness, Setup};
use dictation_ui::inputs::AudioSource;
use gpui_kit::{App, Global, Subscription};

use super::keeping;
use crate::names::HERE;

struct FollowingTheChoice {
    _following: Subscription,
}

impl Global for FollowingTheChoice {}

pub(crate) fn start(data_dir: &Path, build: &'static str, cx: &mut App) {
    start_with(Setup::nemotron(model_dir(data_dir)), data_dir, build, cx);
}

/// As the app starts it, but knowing at once that the model runs here, as a Mac does, so no thread finds it out and
/// wakes a test's scheduler from there.
#[cfg(test)]
pub(crate) fn start_known(data_dir: &Path, build: &'static str, cx: &mut App) {
    let setup = Setup { runs_here: dictation::RunsHere::Known(Ok(())), ..Setup::nemotron(model_dir(data_dir)) };
    start_with(setup, data_dir, build, cx);
}

fn model_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("dictation").join("model-asr-nemotron")
}

fn start_with(setup: Setup, data_dir: &Path, build: &'static str, cx: &mut App) {
    if cx.has_global::<FollowingTheChoice>() {
        return;
    }
    keeping::start(data_dir, build, cx);
    super::elsewhere::start(cx);
    begin(Model::new(setup), AudioSource::Microphone, cx);
}

fn begin(model: Model, audio: AudioSource, cx: &mut App) {
    dictation_ui::unavailable(cx);
    dictation_model::hold(model, audio, HERE, cx);
    let following = crate::settings::observe_in_app(cx, follow_the_choice);
    cx.set_global(FollowingTheChoice { _following: following });
    follow_the_choice(cx);
}

/// Turning it off ends any recording first.
pub(super) fn follow_the_choice(cx: &mut App) {
    let on = crate::settings::get(cx).dictation == Choice::On;
    let model = dictating(cx).model.clone();
    if on {
        return model.turn_on();
    }
    if !matches!(model.readiness(), Readiness::Off) {
        dictation_ui::unavailable(cx);
    }
    model.turn_off();
}

pub(super) fn readiness(cx: &App) -> Readiness {
    dictating(cx).model.readiness()
}

/// Not until it's been found, which is while nothing that dictates shows.
pub(crate) fn runs_here(cx: &App) -> bool {
    dictating(cx).model.runs_here() == Some(Ok(()))
}

pub(crate) fn ready(cx: &App) -> bool {
    dictating(cx).model.is_ready()
}

/// How ready dictation is, as conversation mode says it on every client.
pub(crate) fn for_conversation(cx: &App) -> client_core::conversation::Readiness {
    use client_core::conversation::Readiness as Says;
    match readiness(cx) {
        Readiness::Off => Says::NotOn,
        Readiness::Downloading => {
            let done = dictating(cx).model.progress().map(|progress| {
                #[expect(clippy::cast_precision_loss, reason = "a bar's width needs nothing like 2^24 steps")]
                let done = progress.done_bytes as f32 / progress.total_bytes.max(1) as f32;
                done
            });
            Says::Downloading(done)
        }
        Readiness::Preparing => Says::Preparing,
        Readiness::Ready => Says::Ready,
        Readiness::Failed(failure) => Says::Failed(failure.why(HERE)),
        Readiness::DoesntRunHere(why) => Says::Failed(why.to_string()),
    }
}

/// Loaded from the folder the product loads them from. Each recording hears only what a test gives it.
#[cfg(any(test, feature = "testing"))]
pub fn use_model(
    model_dir: std::path::PathBuf,
    files: models::ModelFiles,
    from: String,
    load: impl Fn(&Path) -> Result<dictation::fake::FakeEngine, dictation::EngineError> + Send + Sync + 'static,
    cx: &mut App,
) {
    let load: dictation::Load = std::sync::Arc::new(move |dir| Ok(Box::new(load(dir)?) as Box<dyn dictation::Engine>));
    let runs_here = dictation::RunsHere::Known(Ok(()));
    let setup = Setup { files, dir: model_dir, from, load, runs_here };
    begin(Model::new(setup), AudioSource::Fed, cx);
}

/// Prepared as soon as the thread starts, since it has no files. Each recording hears only what a test gives it.
#[cfg(any(test, feature = "testing"))]
pub fn use_engine(engine: dictation::fake::FakeEngine, cx: &mut App) {
    let files = models::ModelFiles { repository: "none", revision: "none", files: &[] };
    let model_dir = dictating(cx).model.dir().to_path_buf();
    use_model(model_dir, files, String::new(), move |_| Ok(engine.clone()), cx);
    crate::settings::change(cx, |settings| settings.dictation = Choice::On);
}

#[cfg(any(test, feature = "testing"))]
pub fn set_on(on: bool, cx: &mut App) {
    let choice = if on { Choice::On } else { Choice::Off };
    crate::settings::change(cx, |settings| settings.dictation = choice);
}

#[cfg(any(test, feature = "testing"))]
pub fn is_ready(cx: &App) -> bool {
    ready(cx)
}
