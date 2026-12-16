use std::path::Path;

use client_core::Hub;
use client_core::conversation::{Needs, Readiness};
use client_core::this_device::Choice;
use client_ui::{Action, StatusBox, Tone};
use conversation::{Conversations, Voices};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::{App, AppContext as _, BorrowAppContext as _, Context, Entity, Global, Subscription, Window};

pub const SPEECH_STATUS: &str = "speech-status";
pub const SPEECH_RETRY: &str = "speech-retry";

struct Speech {
    voices: Voices,
    on: bool,
    _following_the_choice: Subscription,
}

impl Global for Speech {}

/// Sets up speech's voices, once, as the app starts. Nothing is fetched until speech is on.
pub(crate) fn start(data_dir: &Path, cx: &mut App) {
    use_voices(Voices::new(data_dir.join("speaking").join("phonon"), "this Mac"), cx);
}

fn use_voices(voices: Voices, cx: &mut App) {
    let changed = voices.changed().clone();
    cx.spawn(async move |cx| {
        while changed.recv_async().await.is_ok() {
            // Touched, so whatever observes it hears, and drawn again, as Settings and every bar show it.
            cx.update(|cx| {
                cx.update_global::<Speech, _>(|_, _| {});
                cx.refresh_windows();
            });
        }
    })
    .detach();
    let following = crate::settings::observe_in_app(cx, follow_the_choice);
    cx.set_global(Speech { voices, on: false, _following_the_choice: following });
    follow_the_choice(cx);
}

/// Off where this device doesn't speak, whatever the settings file says.
fn follow_the_choice(cx: &mut App) {
    let settings = crate::settings::get(cx);
    let on = conversation::speaks_here() && settings.speech == Choice::On;
    cx.update_global::<Speech, _>(|speech, _| {
        speech.voices.set_speed(settings.speech_speed);
        if speech.on != on {
            speech.on = on;
            if on { speech.voices.turn_on() } else { speech.voices.turn_off() }
        }
    });
}

pub(crate) fn retry(cx: &App) {
    if let Some(voices) = voices(cx) {
        voices.turn_on();
    }
}

pub(crate) fn conversations(hub: Hub, cx: &mut App) -> Entity<Conversations> {
    let conversations = cx.new(|_| Conversations::new(hub));
    let changed = conversations.read(cx).changed().clone();
    let held = conversations.downgrade();
    cx.spawn(async move |cx| {
        while changed.recv_async().await.is_ok() {
            cx.update(|cx| {
                if let Some(conversations) = held.upgrade() {
                    crate::reading_aloud::conversations_changed(&conversations, cx);
                }
                cx.refresh_windows();
            });
        }
    })
    .detach();
    crate::reading_aloud::follow(&conversations, cx);
    conversations
}

/// `None` before [`start`], as in a test of something else.
pub(crate) fn voices(cx: &App) -> Option<&Voices> {
    cx.try_global::<Speech>().map(|speech| &speech.voices)
}

/// Hears each change to how speech stands, and to which voices it uses.
pub(crate) fn observe_speech(cx: &mut App, changed: impl FnMut(&mut App) + 'static) -> Subscription {
    cx.observe_global::<Speech>(changed)
}

pub(crate) fn needs(cx: &App) -> Needs {
    Needs { dictation: crate::dictating::for_conversation(cx), speech: speech(cx) }
}

/// Not on before [`start`], as in a test of something else.
pub fn speech(cx: &App) -> Readiness {
    voices(cx).map_or(Readiness::NotOn, Voices::ready)
}

pub(crate) fn size() -> String {
    format!("{} MB", (conversation::FILES.size_bytes() + 500_000) / 1_000_000)
}

pub(crate) fn status_box(cx: &App) -> Option<StatusBox> {
    let said = |icon, tone, lead: &str, detail: String| StatusBox {
        id: SPEECH_STATUS,
        icon,
        tone,
        lead: Some(lead.to_string().into()),
        detail: detail.into(),
        progress: None,
        action: None,
    };
    Some(match voices(cx)?.ready() {
        Readiness::NotOn => return None,
        Readiness::Downloading(done) => {
            let detail = done.map_or_else(String::new, |done| format!("{:.0}% of {}.", done * 100.0, size()));
            StatusBox { progress: done, ..said(Lucide::Download, Tone::Busy, "Downloading the voice.", detail) }
        }
        Readiness::Preparing => said(Lucide::LoaderCircle, Tone::Busy, "Preparing the voice.", String::new()),
        Readiness::Ready => {
            said(Lucide::CircleCheck, Tone::Done, "Ready.", format!("The voice is on this Mac, {}.", size()))
        }
        Readiness::Failed(why) => {
            let retry = Action { id: SPEECH_RETRY, label: "Retry", off: false, act: |cx| retry(cx) };
            StatusBox {
                action: Some(retry),
                ..said(Lucide::CircleX, Tone::Failed, "Couldn't download the voice:", why)
            }
        }
    })
}

/// Conversation mode needs dictation and speech, neither of them Off.
pub(crate) fn offered(cx: &App) -> bool {
    speech_offered(cx) && crate::settings::get(cx).dictation != Choice::Off && crate::dictating::runs_here(cx)
}

/// Whether conversation mode can be on this device, whatever's chosen: where it speaks and dictation runs.
pub(crate) fn converses_here(cx: &App) -> bool {
    conversation::speaks_here() && crate::dictating::runs_here(cx)
}

/// Speech is shown where this device speaks, and nothing reads aloud with it Off.
pub(crate) fn speech_offered(cx: &App) -> bool {
    conversation::speaks_here() && crate::settings::get(cx).speech != Choice::Off
}

pub(crate) fn observe_needs<V: 'static>(
    window: &mut Window,
    cx: &mut Context<V>,
    changed: impl Fn(&mut V, &mut Window, &mut Context<V>) + Clone + 'static,
) -> [Subscription; 2] {
    let speech = changed.clone();
    [
        crate::dictating::observe_in(window, cx, changed),
        cx.observe_global_in::<Speech>(window, move |view, window, cx| speech(view, window, cx)),
    ]
}

#[cfg(any(test, feature = "testing"))]
pub fn fetch_the_voice_from(model_dir: &Path, from: String, cx: &mut App) {
    use_voices(Voices::fetched_from(model_dir.to_path_buf(), "this Mac", from), cx);
    crate::settings::change(cx, |settings| settings.speech = Choice::On);
}

#[cfg(any(test, feature = "testing"))]
pub fn use_a_silent_voice(cx: &mut App) {
    use_voices(Voices::silent(), cx);
}

#[cfg(any(test, feature = "testing"))]
pub fn set_speech_on(on: bool, cx: &mut App) {
    let choice = if on { Choice::On } else { Choice::Off };
    crate::settings::change(cx, |settings| settings.speech = choice);
}

#[cfg(any(test, feature = "testing"))]
pub fn is_ready(cx: &App) -> bool {
    needs(cx).ready()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use dictation::{DoesntRunHere, EngineError, Model, RunsHere, Setup};
    use dictation_ui::inputs::AudioSource;
    use gpui_kit::TestAppContext;

    /// With Dictation and Speech as they start, Ask first.
    #[gpui_kit::test]
    fn the_speaker_needs_only_speech_but_conversation_mode_needs_dictation_to_run_too(cx: &mut TestAppContext) {
        for (runs_here, dictates) in [(Ok(()), true), (Err(DoesntRunHere::OlderMacos), false)] {
            let dir = std::env::temp_dir().join("desktop-conversing-unused");
            let load: dictation::Load = Arc::new(|_| Err(EngineError("nothing loads".to_string())));
            let runs_here = RunsHere::Known(runs_here);
            let model =
                Model::new(Setup { files: model_asr_nemotron::MODEL, dir, from: String::new(), load, runs_here });

            cx.update(|cx| client_ui::dictation_model::hold(model, AudioSource::Fed, crate::names::HERE, cx));

            cx.update(|cx| {
                let speaks = conversation::speaks_here();
                assert_eq!(super::speech_offered(cx), speaks, "dictates: {dictates}");
                assert_eq!(super::converses_here(cx), speaks && dictates, "dictates: {dictates}");
                assert_eq!(super::offered(cx), speaks && dictates, "dictates: {dictates}");
            });
        }
    }
}
