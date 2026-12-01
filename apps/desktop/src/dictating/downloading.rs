//! How far the model's download has got, which only what shows it follows.

use gpui_kit::{App, Context, Global, Subscription};
use models::Progress;

/// Set again each time the model's download gets further. It's apart from how dictation stands, so only what shows
/// how far, Settings and the composer's microphone, draws again as it changes, and only while it shows it.
pub(super) struct ModelDownload;

impl Global for ModelDownload {}

/// How much of the model is here, while it's being downloaded, once the download has said.
pub(super) fn progress(cx: &App) -> Option<Progress> {
    super::readiness::dictating(cx).model.progress()
}

/// Has a view drawn again as the download gets further, while `showing` says it shows how far.
pub(crate) fn observe_progress<V: 'static>(
    cx: &mut Context<V>,
    showing: impl Fn(&V, &App) -> bool + 'static,
) -> Subscription {
    cx.observe_global::<ModelDownload>(move |view, cx| {
        if showing(view, cx) {
            cx.notify();
        }
    })
}
