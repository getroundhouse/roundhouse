//! How dictation stands, as `dictation::Model` says, which follows the person's choice in Settings: off, downloading
//! the model, preparing it, ready, failed, or on a macOS too old for it. The app draws it again as it changes, and
//! logs each failure. Each recording belongs to its field attachment, which ends it when the field goes, so the model
//! keeps none.

use std::path::Path;
use std::sync::Arc;

use dictation::{AudioIn, Failure, Model, Readiness, Setup};
use gpui_kit::{App, AsyncApp, BorrowAppContext as _, Context, Global, Subscription, Task};

use super::downloading::{self, ModelDownload};
use super::keeping;
use crate::settings::Choice;

/// This device, as what's said of the model names it.
pub(super) const HERE: &str = "this Mac";

/// What the app holds of dictation.
pub(super) struct Dictating {
    pub(super) model: Model,
    /// What recordings hear: the microphone, or what a test gives them.
    pub(super) audio: AudioIn,
    /// The last failure logged, so each is logged once.
    logged: Option<Arc<Failure>>,
    /// Draw again what shows how the model stands, and how far its download has got, as each changes.
    _following: [Task<()>; 2],
    _following_the_choice: Subscription,
}

impl Global for Dictating {}

/// Has dictation follow the person's choices, with the model, and what they dictate, kept in `data_dir`, by `build`.
/// Once, as the app starts.
pub(crate) fn start(data_dir: &Path, build: &'static str, cx: &mut App) {
    if cx.has_global::<Dictating>() {
        return;
    }
    keeping::start(data_dir, build, cx);
    super::elsewhere::start(cx);
    let model = Model::new(Setup::nemotron(data_dir.join("dictation").join("nemotron")));
    begin(model, AudioIn::Microphone, cx);
}

fn begin(model: Model, audio: AudioIn, cx: &mut App) {
    dictation_ui::unavailable(cx);
    let changed = model.changed().clone();
    let stands = cx.spawn(async move |cx: &mut AsyncApp| {
        while changed.recv_async().await.is_ok() {
            cx.update(|cx| cx.update_global::<Dictating, _>(|dictating, _| dictating.log_a_new_failure()));
        }
    });
    let progressed = model.progressed().clone();
    let progress = cx.spawn(async move |cx: &mut AsyncApp| {
        while progressed.recv_async().await.is_ok() {
            cx.update(|cx| cx.set_global(ModelDownload));
        }
    });
    let following_the_choice = crate::settings::observe_in_app(cx, follow_the_choice);
    cx.set_global(Dictating {
        model,
        audio,
        logged: None,
        _following: [stands, progress],
        _following_the_choice: following_the_choice,
    });
    cx.set_global(ModelDownload);
    follow_the_choice(cx);
}

impl Dictating {
    /// Logs why the model couldn't be made ready, once for each time it couldn't.
    fn log_a_new_failure(&mut self) {
        let Readiness::Failed(failure) = self.model.readiness() else { return };
        if self.logged.as_ref().is_some_and(|logged| Arc::ptr_eq(logged, &failure)) {
            return;
        }
        let error = failure.why(HERE);
        tracing::warn!(name: "dictation.unready", step = failure.step(), error, "Dictation couldn't be made ready");
        self.logged = Some(failure);
    }
}

/// What the app holds of dictation, which [`start`] makes before any window opens, so it's there whenever it's asked
/// for.
pub(super) fn dictating(cx: &App) -> &Dictating {
    cx.global::<Dictating>()
}

/// Turns dictation on or off as the person chose, once that changes. Turning it off ends any recording first.
pub(super) fn follow_the_choice(cx: &mut App) {
    let on = sound::HEARS && crate::settings::get(cx).dictation == Choice::On;
    let model = dictating(cx).model.clone();
    if on {
        return model.turn_on();
    }
    if !matches!(model.readiness(), Readiness::Off) {
        dictation_ui::unavailable(cx);
    }
    model.turn_off();
}

/// Tries again after a failure.
pub(crate) fn retry(cx: &mut App) {
    dictating(cx).model.retry();
}

/// Has a view hear whenever how dictation stands changes.
pub(crate) fn observe<V: 'static>(
    cx: &mut Context<V>,
    changed: impl Fn(&mut V, &mut Context<V>) + 'static,
) -> Subscription {
    cx.observe_global::<Dictating>(changed)
}

/// Has a view hear, in `window`, whenever how dictation stands changes.
pub(crate) fn observe_in<V: 'static>(
    window: &mut gpui_kit::Window,
    cx: &mut Context<V>,
    changed: impl Fn(&mut V, &mut gpui_kit::Window, &mut Context<V>) + 'static,
) -> Subscription {
    cx.observe_global_in::<Dictating>(window, changed)
}

/// How dictation stands.
pub(super) fn readiness(cx: &App) -> Readiness {
    dictating(cx).model.readiness()
}

/// Whether the model is being deleted.
pub(super) fn deleting(cx: &App) -> bool {
    dictating(cx).model.is_deleting()
}

/// How much of the model is on this Mac.
pub(super) fn bytes_on_disk(cx: &App) -> u64 {
    dictating(cx).model.bytes_on_disk()
}

/// How big the model is, whole.
pub(super) fn model_size_bytes(cx: &App) -> u64 {
    dictating(cx).model.files().size_bytes()
}

/// Whether this Mac can run the model, so prompts can offer dictation.
pub(crate) fn runs_here(cx: &App) -> bool {
    sound::HEARS && dictating(cx).model.runs_here()
}

/// Whether opted-in fields can be dictated to.
pub(crate) fn ready(cx: &App) -> bool {
    dictating(cx).model.is_ready()
}

/// How dictation stands, as conversation mode says it on every client, which needs it to hear the person.
pub(crate) fn for_conversation(cx: &App) -> client_core::conversation::Readiness {
    use client_core::conversation::Readiness as Says;
    match readiness(cx) {
        Readiness::Off => Says::NotOn,
        Readiness::Downloading => {
            let done = downloading::progress(cx).map(|progress| {
                #[expect(clippy::cast_precision_loss, reason = "a bar's width needs nothing like 2^24 steps")]
                let done = progress.done_bytes as f32 / progress.total_bytes.max(1) as f32;
                done
            });
            Says::Downloading(done)
        }
        Readiness::Preparing => Says::Preparing,
        Readiness::Ready => Says::Ready,
        Readiness::Failed(failure) => Says::Failed(failure.why(HERE)),
        Readiness::DoesntRunHere => Says::Failed(super::words::needs_newer_macos()),
    }
}

/// Has dictation use the model `files`, kept in `model_dir`, downloading any that aren't there from `from`, and loading
/// them with `load`, from the folder the product loads them from, on the thread that hears what's dictated. Each
/// recording hears only what a test gives it, as `WorkspacePane::hear` does. It follows the choice from now, as it
/// does once the app starts.
#[cfg(any(test, feature = "testing"))]
pub fn use_model(
    model_dir: std::path::PathBuf,
    files: models::ModelFiles,
    from: String,
    load: impl Fn(&Path) -> Result<dictation::fake::FakeEngine, dictation::EngineError> + Send + Sync + 'static,
    cx: &mut App,
) {
    let load: dictation::Load = Arc::new(move |dir| Ok(Box::new(load(dir)?) as Box<dyn dictation::Engine>));
    let setup = Setup { files, dir: model_dir, from, load, runs_here: || true };
    begin(Model::new(setup), AudioIn::Fed, cx);
}

/// Turns dictation on with `engine` as its model, which has no files, so it's prepared as soon as the thread starts,
/// and ready once [`is_ready`] says so. Each recording hears only what a test gives it. The model's folder is the
/// app's, in the test's own data directory.
#[cfg(any(test, feature = "testing"))]
pub fn use_engine(engine: dictation::fake::FakeEngine, cx: &mut App) {
    let files = models::ModelFiles { repository: "none", revision: "none", files: &[] };
    let model_dir = dictating(cx).model.dir().to_path_buf();
    use_model(model_dir, files, String::new(), move |_| Ok(engine.clone()), cx);
    crate::settings::change(cx, |settings| settings.dictation = Choice::On);
}

/// Turns dictation on, or off, as the person can in Settings.
#[cfg(any(test, feature = "testing"))]
pub fn set_on(on: bool, cx: &mut App) {
    let choice = if on { Choice::On } else { Choice::Off };
    crate::settings::change(cx, |settings| settings.dictation = choice);
}

/// Whether opted-in fields can be dictated to, for a test to wait for.
#[cfg(any(test, feature = "testing"))]
pub fn is_ready(cx: &App) -> bool {
    ready(cx)
}
