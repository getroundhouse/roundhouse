//! What an app holds of dictation's model: the model, and what its recordings hear. It draws again what shows how the
//! model stands, and how far its download has got, as each changes, and logs each failure once. The app turns it on
//! and off as the person chooses, and says what to call the device.

use std::sync::Arc;

use dictation::{AudioIn, Failure, Model, Readiness};
use gpui_kit::{App, AsyncApp, BorrowAppContext as _, Context, Global, Subscription, Task, Window};

/// What the app holds of dictation.
pub struct Dictating {
    pub model: Model,
    /// What recordings hear: the microphone, or what a test gives them.
    pub audio: AudioIn,
    /// This device, as what's said of the model names it, such as "this Mac".
    here: &'static str,
    /// The last failure logged, so each is logged once.
    logged: Option<Arc<Failure>>,
    /// Draw again what shows how the model stands, and how far its download has got, as each changes.
    _following: [Task<()>; 2],
}

impl Global for Dictating {}

/// Set again each time the model's download gets further. It's apart from how dictation stands, so only what shows
/// how far draws again as it changes, and only while it shows it.
struct ModelDownload;

impl Global for ModelDownload {}

/// Holds `model`, whose recordings hear `audio`, on the device `here` names, in place of any held before.
pub fn hold(model: Model, audio: AudioIn, here: &'static str, cx: &mut App) {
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
    cx.set_global(Dictating { model, audio, here, logged: None, _following: [stands, progress] });
    cx.set_global(ModelDownload);
}

impl Dictating {
    /// Logs why the model couldn't be made ready, once for each time it couldn't.
    fn log_a_new_failure(&mut self) {
        let Readiness::Failed(failure) = self.model.readiness() else { return };
        if self.logged.as_ref().is_some_and(|logged| Arc::ptr_eq(logged, &failure)) {
            return;
        }
        let error = failure.why(self.here);
        tracing::warn!(name: "dictation.unready", step = failure.step(), error, "Dictation couldn't be made ready");
        self.logged = Some(failure);
    }
}

/// What the app holds of dictation, which it holds before any window opens, so it's there whenever it's asked for.
pub fn dictating(cx: &App) -> &Dictating {
    cx.global::<Dictating>()
}

/// Tries again after a failure.
pub fn retry(cx: &mut App) {
    dictating(cx).model.retry();
}

/// Has a view hear whenever how dictation stands changes.
pub fn observe<V: 'static>(cx: &mut Context<V>, changed: impl Fn(&mut V, &mut Context<V>) + 'static) -> Subscription {
    cx.observe_global::<Dictating>(changed)
}

/// Has a view hear, in `window`, whenever how dictation stands changes.
pub fn observe_in<V: 'static>(
    window: &mut Window,
    cx: &mut Context<V>,
    changed: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
) -> Subscription {
    cx.observe_global_in::<Dictating>(window, changed)
}

/// Has a view drawn again as the download gets further, while `showing` says it shows how far.
pub fn observe_progress<V: 'static>(cx: &mut Context<V>, showing: impl Fn(&V, &App) -> bool + 'static) -> Subscription {
    cx.observe_global::<ModelDownload>(move |view, cx| {
        if showing(view, cx) {
            cx.notify();
        }
    })
}
