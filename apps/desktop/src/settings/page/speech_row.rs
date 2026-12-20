//! Settings' speech row, shown only where `conversation::SPEAKS`.

use std::rc::Rc;

use conversation::Speed;
use gpui_kit::{App, Window};

use super::{Control, Setting};
use crate::settings::{change, get};

const CHOICE: &str = "settings-speech";

const SPEED: &str = "settings-speech-speed";

pub(super) fn setting() -> Setting {
    Setting {
        name: "Speech",
        does: "Read replies aloud in conversation mode using a 65 MB voice downloaded once to this Mac. \
               Ask first prompts you before enabling speech.",
        control: Control::ask_first(CHOICE, |settings| settings.speech, |settings, choice| settings.speech = choice),
        status_box: Some(Box::new(crate::conversing::status_box)),
    }
}

pub(super) fn speed() -> Setting {
    Setting {
        name: "Speech speed",
        does: "Faster reads at about 1.2× normal speed and Fastest at 1.4×.",
        control: Control::Choice {
            id: SPEED,
            chosen: Box::new(|cx| get(cx).speech_speed.name().into()),
            menu: Rc::new(speeds),
        },
        status_box: None,
    }
}

fn speeds(mut menu: look::Menu, _: &mut Window, cx: &mut App) -> look::Menu {
    let chosen = get(cx).speech_speed;
    for speed in Speed::ALL {
        let item = look::menu_row(speed.name()).chosen(speed == chosen);
        menu = menu.row(item.on_choose(move |_, cx| change(cx, |settings| settings.speech_speed = speed)));
    }
    menu
}

#[cfg(test)]
mod tests {
    use super::setting;

    #[test]
    fn what_it_says_it_downloads_is_what_there_is() {
        let size = crate::conversing::size();
        assert!(setting().does.contains(&size), "{size}");
    }
}
