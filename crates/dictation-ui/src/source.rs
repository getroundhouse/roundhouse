use dictation::{Hints, Recording, Update};
use gpui_kit::{App, AppContext as _, Context, Global, Task, WeakEntity};
use sound::Quieting;

use crate::{About, Field, Keeping, Sent, Taken};

type Record = fn(Hints, &App) -> Option<Listening>;

pub struct Listening {
    pub recording: Recording,
    pub updates: flume::Receiver<Update>,
    /// `None` unless the person chose to keep what they dictate.
    pub taken: Option<Taken>,
}

/// Installed once by the app, whose callbacks answer without I/O. An app without a source has no dictation.
pub struct Source {
    pub ready: fn(&App) -> bool,
    pub record: Record,
    pub uses_microphone: fn(&App) -> bool,
    pub quiets: fn(Quieting, &App) -> bool,
    pub keep: fn(Keeping, &mut App),
    /// Whether or not any of it was dictated.
    pub sent: fn(Sent, &mut App),
}

impl Global for Source {}

#[derive(Default)]
struct Active(Option<WeakEntity<Field>>);
impl Global for Active {}

/// Installs key-release handling around every window, including the dialogs the kit draws beside the app's view.
pub fn install(source: Source, cx: &mut App) {
    if !cx.has_global::<Source>() {
        crate::keys::install(cx);
        // Quitting drops no field, so this ends the one dictated to, which puts back what it quieted, and waits for
        // that, as long as quitting waits for anything.
        cx.on_app_quit(|cx| {
            unavailable(cx);
            sound::restored()
        })
        .detach();
    }
    cx.set_global(source);
}

pub(crate) fn ready(cx: &App) -> bool {
    cx.try_global::<Source>().is_some_and(|source| (source.ready)(cx))
}

pub(crate) fn uses_microphone(cx: &App) -> bool {
    cx.try_global::<Source>().is_some_and(|source| (source.uses_microphone)(cx))
}

pub(crate) fn quiets(how: Quieting, cx: &App) -> bool {
    cx.try_global::<Source>().is_some_and(|source| (source.quiets)(how, cx))
}

pub(crate) struct Recorded {
    pub(crate) listening: Listening,
    pub(crate) about: About,
}

pub(crate) fn record(about: About, cx: &App) -> Option<Recorded> {
    let listening = (cx.try_global::<Source>()?.record)(about.hints.clone(), cx)?;
    Some(Recorded { listening, about })
}

pub(crate) fn keep(keeping: Keeping, cx: &mut App) {
    if let Some(source) = cx.try_global::<Source>() {
        (source.keep)(keeping, cx);
    }
}

pub(crate) fn sent(sent: Sent, cx: &mut App) {
    if let Some(source) = cx.try_global::<Source>() {
        (source.sent)(sent, cx);
    }
}

/// Including one still listening towards a held Space or the right Command key in another app. The old field keeps
/// finalized text and drops its task, so late updates can't reach the new target.
pub(crate) fn claim(cx: &mut Context<Field>) {
    crate::elsewhere::end(cx);
    let this = cx.weak_entity();
    let old = cx.default_global::<Active>().0.replace(this.clone());
    if let Some(old) = old.filter(|old| *old != this) {
        let _ = old.update(cx, Field::end);
    }
}

pub(crate) fn active(cx: &App) -> Option<WeakEntity<Field>> {
    cx.try_global::<Active>()?.0.clone()
}

pub(crate) fn end_fields(cx: &mut App) {
    if let Some(field) = active(cx) {
        let _ = field.update(cx, Field::end);
    }
}

/// Dropping an engine's handle alone lets an existing recording continue, so the app calls this before it lets that
/// handle go.
pub fn unavailable(cx: &mut App) {
    crate::elsewhere::end(cx);
    end_fields(cx);
}

/// Stops what's being dictated in one of the app's fields as letting go does, so what was said goes in. The task ends
/// once the recording is over, and it's `None` with nothing being dictated there.
pub fn finish(cx: &mut App) -> Option<Task<()>> {
    let over = active(cx)?.update(cx, Field::finish).ok()??;
    Some(cx.background_spawn(async move {
        let _ = over.recv_async().await;
    }))
}

#[cfg(any(test, feature = "testing"))]
fn recording(cx: &App) -> Option<&dictation::Recording> {
    let field = active(cx).and_then(|field| field.upgrade());
    field.and_then(|field| field.read(cx).recording()).or_else(|| crate::elsewhere::recording(cx))
}

#[cfg(any(test, feature = "testing"))]
pub fn hear(audio: &[f32], cx: &App) {
    if let Some(recording) = recording(cx) {
        for buffer in audio.chunks(160) {
            recording.feed(buffer.to_vec());
        }
    }
}

#[cfg(any(test, feature = "testing"))]
pub fn lose_the_microphone(error: sound::MicrophoneError, cx: &App) {
    if let Some(recording) = recording(cx) {
        recording.lose_the_microphone(error);
    }
}

#[cfg(any(test, feature = "testing"))]
pub fn quiets_while_dictating(how: Quieting, cx: &App) -> bool {
    recording(cx).is_some_and(|recording| recording.quiets(how))
}
