use std::rc::Rc;
use std::sync::LazyLock;

use gpui_kit::{App, Window};
use sound::Quieting;

use super::{Control, Setting};
use crate::names::HERE;
use crate::settings::{change, get};

const CHOICE: &str = "settings-dictation";

const LANGUAGE: &str = "settings-dictation-language";

pub(super) fn setting() -> Setting {
    static DOES: LazyLock<String> = LazyLock::new(|| {
        format!(
            "Dictate prompts and written answers by holding Space in their text fields. Prompts also have a \
             microphone button. It needs a model of {}, downloaded once, which hears you on {HERE}, so nothing you \
             say leaves it. Ask first shows the microphone, and downloads the model once you click it and say so.",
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

pub(super) fn language() -> Setting {
    Setting {
        name: "Dictation language",
        does: "The language you dictate in. Auto tells which from what you say. Choosing yours hears it better, and \
               never writes it in another alphabet, as Auto can a short phrase said quickly, such as English in Cyrillic.",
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
        does: "Hold the right Command key in any app, such as Slack, a browser or Notes, and say what to write. It goes \
               in where you're typing once you let go. Pressing another key with it, as in a shortcut, dictates \
               nothing. It needs Dictation on, and Accessibility and Input Monitoring in Permissions.",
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
            "Pause the music or video playing while you dictate, and play it again once you stop, whatever speakers \
             it plays from. Only the app your keyboard's play key controls pauses.",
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
            "Keep what you dictate on {HERE}: its audio, what was written, what you then sent, the words it was heard \
             with, and what those were picked from, such as what you'd typed and your changed files' names. \
             Dictation can then be tried again on what you really say. None of it is uploaded. Turning it off keeps \
             what's there until you delete it."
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
            "a model of 0.6 GB, downloaded once, which hears you on this Mac"
        } else {
            "a model of 0.7 GB, downloaded once, which hears you on this computer"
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
