use std::rc::Rc;
use std::sync::LazyLock;

use client_ui::{StatusBox, Tone};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::{Anchor, AnyElement, App, IntoElement as _, ParentElement as _, Window};
use sound::Quieting;

use super::{Control, Setting};
use crate::names::HERE;
use crate::settings::{change, get};

const CHOICE: &str = "settings-dictation";

const LANGUAGE: &str = "settings-dictation-language";

pub(super) fn setting() -> Setting {
    static DOES: LazyLock<String> = LazyLock::new(|| {
        format!(
            "Hold Space in a prompt or answer, or click the microphone. Ask first waits for permission to download \
             the {} model. Audio stays on {HERE}.",
            client_ui::dictation_status::model_size()
        )
    });
    Setting {
        name: "Dictation",
        does: &DOES,
        control: Control::ask_first(
            CHOICE,
            |settings| settings.dictation,
            |settings, choice| settings.dictation = choice,
        ),
        status_box: Some(Box::new(crate::dictating::status_box)),
    }
}

pub(super) fn microphone() -> Setting {
    Setting {
        name: "Microphone",
        does: "Choose a microphone for Roundhouse. Using your computer’s mic keeps Bluetooth headphones in music mode.",
        control: Control::Microphone,
        status_box: None,
    }
}

/// Only the saved mic needs checking when the row appears. Opening the menu refreshes that check too.
pub(super) fn microphone_row(setting: &Setting, window: &mut Window, cx: &mut App) -> AnyElement {
    use dictation_ui::inputs;

    let saved = get(cx).dictation_microphone;
    let current = saved.as_ref().map(|mic| {
        window.use_keyed_state(format!("voice-input-{}", mic.id), cx, |_, cx| {
            let reading = inputs::current_name(mic.clone(), cx);
            cx.spawn(async move |this, cx| {
                let result = reading.await;
                let _ = this.update(cx, |name: &mut Option<Result<String, sound::MicrophoneError>>, cx| {
                    if name.is_none() {
                        *name = Some(result);
                        cx.notify();
                    }
                });
            })
            .detach();
            None
        })
    });
    let checked = current.as_ref().and_then(|value| value.read(cx).as_ref());
    let chosen = match checked {
        Some(Ok(name)) => name,
        _ => saved.as_ref().map_or(inputs::DEFAULT, |mic| mic.name.as_str()),
    };
    let label = format!("{}: {chosen}", setting.name);
    let status = matches!(checked, Some(Err(sound::MicrophoneError::Disconnected(_)))).then(|| StatusBox {
        id: "microphone-missing",
        icon: Lucide::TriangleAlert,
        tone: Tone::Problem,
        lead: Some(format!("{chosen} is disconnected.").into()),
        detail: "Dictation uses the system’s default microphone until it’s back.".into(),
        progress: None,
        action: None,
    });
    let control = super::rows::select(inputs::INPUT, chosen.to_owned()).accessibility_label(label).menu(
        Anchor::TopRight,
        move |menu, window, cx| {
            let check = current.as_ref().zip(saved.clone()).map(|(current, saved)| (current.downgrade(), saved));
            crate::dictating::INPUTS.menu_updating(menu, window, cx, move |list, cx| {
                if let Some((current, saved)) = check {
                    let _ = current.update(cx, |name, cx| {
                        *name = Some(list.name_of(&saved));
                        cx.notify();
                    });
                }
            })
        },
    );
    super::rows::setting(setting.name, setting.does, control, window, cx)
        .children(status.map(|status| status.draw(window, cx)))
        .into_any_element()
}

pub(super) fn language() -> Setting {
    Setting {
        name: "Dictation language",
        does: "Auto detects the language. Choose one to improve recognition and keep short phrases in the right alphabet.",
        control: Control::Choice {
            id: LANGUAGE,
            chosen: Box::new(|cx| get(cx).dictation_language.name().into()),
            menu: Rc::new(languages),
        },
        status_box: None,
    }
}

pub(super) fn elsewhere() -> Setting {
    Setting {
        name: "Dictate in other apps",
        does: "Hold right Command to dictate where you’re typing. Release to insert text. Shortcuts still work. \
               Turn on Dictation and allow Control other apps and Input Monitoring in Permissions.",
        control: Control::Switch {
            is_on: Box::new(|cx| Some(get(cx).dictate_elsewhere)),
            set: Rc::new(crate::dictating::elsewhere::choose),
        },
        status_box: Some(Box::new(crate::dictating::elsewhere::status_box)),
    }
}

/// What muting leaves playing. Windows mutes in software an output it can't mute itself, so nothing plays on there.
const PLAYS_ON: &str = if cfg!(target_os = "macos") {
    " A display's speakers, and some USB speakers and amps, whose volume only they can set, play on."
} else {
    ""
};

pub(super) fn quieting(how: Quieting) -> Setting {
    static MUTES: LazyLock<String> = LazyLock::new(|| {
        format!(
            "Mute {HERE}'s sound while you dictate, and unmute it once you stop, so music or a video doesn't drown \
             you out.{PLAYS_ON}"
        )
    });
    let (name, does) = match how {
        Quieting::MuteOutput => ("Mute sound while dictating", MUTES.as_str()),
        Quieting::PauseMedia => (
            "Pause media while dictating",
            "Pause the app controlled by your keyboard’s play key. Playback resumes when you stop.",
        ),
    };
    Setting {
        name,
        does,
        control: Control::Switch {
            is_on: Box::new(move |cx| Some(get(cx).quiets_while_dictating(how))),
            set: Rc::new(move |on, cx| change(cx, |settings| settings.set_quiets_while_dictating(how, on))),
        },
        status_box: None,
    }
}

pub(super) fn keeping() -> Setting {
    static DOES: LazyLock<String> = LazyLock::new(|| {
        format!(
            "Save audio, transcripts, sent text and recognition context (including typed text and changed file names) \
             on {HERE} for testing. Nothing is uploaded. Recordings stay until you delete them, even after you turn this off."
        )
    });
    Setting {
        name: "Keep recordings",
        does: &DOES,
        control: Control::Switch {
            is_on: Box::new(|cx| Some(get(cx).keep_recordings)),
            set: Rc::new(|on, cx| change(cx, |settings| settings.keep_recordings = on)),
        },
        status_box: Some(Box::new(crate::dictating::keeping::status_box)),
    }
}

/// Lists the dictation languages in a menu that scrolls, since there are too many to fit.
fn languages(mut menu: look::Menu, _: &mut Window, cx: &mut App) -> look::Menu {
    let chosen = get(cx).dictation_language;
    for language in dictation::Language::ALL {
        let item = look::menu_row(language.name()).chosen(language == chosen);
        menu = menu.row(item.on_choose(move |_, cx| change(cx, |settings| settings.dictation_language = language)));
    }
    menu.scrolls()
}

#[cfg(test)]
mod tests {
    use sound::Quieting;

    use super::{quieting, setting};

    /// Each platform's, which a new model's files change.
    #[test]
    fn it_says_how_big_this_platforms_model_is_and_where_it_hears() {
        let says = if cfg!(target_os = "macos") {
            "0.6 GB model. Audio stays on this Mac"
        } else {
            "0.7 GB model. Audio stays on this computer"
        };

        assert!(setting().does.contains(says), "{}", setting().does);
    }

    /// Each platform's, which says what a Mac's muting leaves playing.
    #[test]
    fn muting_says_whose_sound_it_mutes_and_what_plays_on() {
        let says = if cfg!(target_os = "macos") {
            "Mute this Mac's sound while you dictate, and unmute it once you stop, so music or a video doesn't drown \
             you out. A display's speakers, and some USB speakers and amps, whose volume only they can set, play on."
        } else {
            "Mute this computer's sound while you dictate, and unmute it once you stop, so music or a video doesn't \
             drown you out."
        };

        assert_eq!(quieting(Quieting::MuteOutput).does, says);
    }
}
