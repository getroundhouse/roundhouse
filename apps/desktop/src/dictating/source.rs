use client_ui::dictation_model::{dictating, uses_microphone};
use dictation::Copied;
use dictation_ui::{Keeping, Listening, Taken};
use gpui_kit::App;

use super::keeping;
use super::readiness::ready;

fn quiets(how: sound::Quieting, cx: &App) -> bool {
    how.is_possible() && crate::settings::get(cx).quiets_while_dictating(how)
}

pub(crate) fn source() -> dictation_ui::Source {
    dictation_ui::Source { ready, record, uses_microphone, quiets, keep, sent: keeping::sent }
}

/// Starts recording, or `None` until dictation is ready, with what's kept of it if the person chose to keep what they
/// dictate.
fn record(hints: dictation::Hints, cx: &App) -> Option<Listening> {
    let dictating = dictating(cx);
    let settings = crate::settings::get(cx);
    let language = settings.dictation_language;
    let options =
        sound::MicrophoneOptions { choice: settings.dictation_microphone, ..sound::MicrophoneOptions::default() };
    let audio = dictating.audio.for_recording(options, cx);
    let model = &dictating.model;
    if !keeping::keeps(cx) {
        let (recording, updates) = model.record(audio, hints, language)?;
        return Some(Listening { recording, updates, taken: None });
    }
    let Copied { recording, updates, audio } = model.record_copying(audio, hints, language)?;
    Some(Listening { recording, updates, taken: Some(Taken { audio, language }) })
}

fn keep(kept: Keeping, cx: &mut App) {
    let revision = dictating(cx).model.files().revision;
    keeping::keep(kept, revision, cx);
}
