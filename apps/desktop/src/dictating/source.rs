use client_ui::dictation_model::dictating;
use dictation::{AudioIn, Copied, Language};
use dictation_ui::{Keeping, Listening, Taken};
use gpui_kit::App;

use super::keeping;
use super::readiness::ready;

/// The system has to allow it first. Otherwise it hears audio a test gives it.
fn hears_the_microphone(cx: &App) -> bool {
    matches!(dictating(cx).audio, AudioIn::Microphone(_))
}

fn quiets(how: sound::Quieting, cx: &App) -> bool {
    how.is_possible() && crate::settings::get(cx).quiets_while_dictating(how)
}

pub(crate) fn source() -> dictation_ui::Source {
    dictation_ui::Source { ready, record, uses_microphone: hears_the_microphone, quiets, keep, sent: keeping::sent }
}

/// Starts recording, or `None` until dictation is ready, with what's kept of it if the person chose to keep what they
/// dictate.
fn record(hints: dictation::Hints, cx: &App) -> Option<Listening> {
    let model = &dictating(cx).model;
    let (audio, language) = recording_settings(cx);
    if !keeping::keeps(cx) {
        let (recording, updates) = model.record(audio, hints, language)?;
        return Some(Listening { recording, updates, taken: None });
    }
    let Copied { recording, updates, audio } = model.record_copying(audio, hints, language)?;
    Some(Listening { recording, updates, taken: Some(Taken { audio, language }) })
}

fn recording_settings(cx: &App) -> (AudioIn, Language) {
    let settings = crate::settings::get(cx);
    let microphone = settings.dictation_microphone;
    let language = settings.dictation_language;
    #[cfg(any(test, feature = "testing"))]
    if !hears_the_microphone(cx) {
        return (super::inputs::fed(microphone, cx), language);
    }
    (AudioIn::Microphone(microphone), language)
}

fn keep(kept: Keeping, cx: &mut App) {
    let revision = dictating(cx).model.files().revision;
    keeping::keep(kept, revision, cx);
}
