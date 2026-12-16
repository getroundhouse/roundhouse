use std::sync::Arc;

use dictation::{Failure, Model, Readiness};
use dictation_ui::inputs::AudioSource;
use gpui_kit::{App, AsyncApp, BorrowAppContext as _, Context, Global, Subscription, Task, Window};

pub struct Dictating {
    pub model: Model,
    pub audio: AudioSource,
    /// Such as "this Mac".
    here: &'static str,
    /// The failure last logged, so each is logged once.
    logged: Option<Arc<Failure>>,
    /// Whether it's been logged that the model can't run here, which stays so while the app runs.
    logged_doesnt_run: bool,
    /// Draw again what shows how the model stands, and how far its download has got, as each changes.
    _following: [Task<()>; 2],
}

impl Global for Dictating {}

/// Apart from how dictation stands, so only what shows how far the download has got draws again as it changes.
struct ModelDownload;

impl Global for ModelDownload {}

pub fn hold(model: Model, audio: AudioSource, here: &'static str, cx: &mut App) {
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
    let mut dictating =
        Dictating { model, audio, here, logged: None, logged_doesnt_run: false, _following: [stands, progress] };
    // An answer known as the model was made never comes as a change.
    dictating.log_a_new_failure();
    cx.set_global(dictating);
    cx.set_global(ModelDownload);
}

impl Dictating {
    fn log_a_new_failure(&mut self) {
        if let Some(Err(why)) = self.model.runs_here()
            && !self.logged_doesnt_run
        {
            tracing::warn!(name: "dictation.doesnt_run_here", %why, "Dictation can't run here");
            self.logged_doesnt_run = true;
        }
        if let Readiness::Failed(failure) = self.model.readiness() {
            self.log_failure(failure);
        }
    }

    fn log_failure(&mut self, failure: Arc<Failure>) {
        if self.logged.as_ref().is_some_and(|logged| Arc::ptr_eq(logged, &failure)) {
            return;
        }
        let error = failure.why(self.here);
        tracing::warn!(name: "dictation.unready", step = failure.step(), error, "Dictation couldn't be made ready");
        self.logged = Some(failure);
    }
}

/// The app holds it before any window opens, so it's there whenever it's asked for.
pub fn dictating(cx: &App) -> &Dictating {
    cx.global::<Dictating>()
}

pub fn uses_microphone(cx: &App) -> bool {
    dictating(cx).audio == AudioSource::Microphone
}

pub fn retry(cx: &mut App) {
    dictating(cx).model.retry();
}

pub fn observe<V: 'static>(cx: &mut Context<V>, changed: impl Fn(&mut V, &mut Context<V>) + 'static) -> Subscription {
    cx.observe_global::<Dictating>(changed)
}

pub fn observe_in<V: 'static>(
    window: &mut Window,
    cx: &mut Context<V>,
    changed: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
) -> Subscription {
    cx.observe_global_in::<Dictating>(window, changed)
}

pub fn observe_progress<V: 'static>(cx: &mut Context<V>, showing: impl Fn(&V, &App) -> bool + 'static) -> Subscription {
    cx.observe_global::<ModelDownload>(move |view, cx| {
        if showing(view, cx) {
            cx.notify();
        }
    })
}
