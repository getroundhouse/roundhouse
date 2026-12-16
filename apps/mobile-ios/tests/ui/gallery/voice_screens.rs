#![cfg(test)]

use super::screens::{Hub, Model, Screen, Step};
use super::worlds;

const fn screen(name: &'static str, steps: &'static [Step]) -> Screen {
    Screen { name, hub: Hub::Holds(worlds::hub), steps }
}

const MENU: Step = Step::WaitFor("popup-menu");
const SHEET: Step = Step::WaitFor("dictation-sheet");
const DICTATION: Step = Step::Tap(mobile::DICTATION);
const MICROPHONE: Step = Step::Tap(mobile::MICROPHONE);
const HOLD: Step = Step::PressLong(mobile::MICROPHONE);
const CONNECTED: Step = Step::Microphones(Some("headset"));
const UNPLUG: Step = Step::Microphones(None);

const TURN_ON: Step = Step::Sequence(&[Step::Tap("settings"), DICTATION, Step::Choose("On")]);
const SETTINGS: Step = Step::Sequence(&[Step::Model(Model::Here), TURN_ON, Step::UntilReady]);
const SETTINGS_PICKER: Step =
    Step::Sequence(&[Step::Model(Model::Here), CONNECTED, TURN_ON, Step::UntilReady, Step::Tap(mobile::INPUT)]);
const OPEN_CHAT: Step = Step::OpenChat(worlds::FOCUS_ROW);
const ACCEPT_OFFER: Step = Step::Sequence(&[OPEN_CHAT, MICROPHONE, Step::Tap(mobile::TURN_ON)]);
const READY: Step = Step::Sequence(&[ACCEPT_OFFER, Step::UntilReady]);
const COMPOSER_PICKER: Step = Step::Sequence(&[
    Step::Model(Model::Here),
    CONNECTED,
    READY,
    Step::Tap("composer"),
    Step::Type("Let’s go with the first option."),
    HOLD,
]);
const CHOOSE_AIRPODS: Step = Step::Choose("AirPods Pro");
const MOBILE_DATA: Step = Step::Sequence(&[Step::Model(Model::Half), Step::OnMobileData]);
const DOWNLOAD_SHEET: Step = Step::WaitFor("action-sheet");
const WAIT_FOR_WIFI: Step = Step::Tap("action-sheet-cancel");

pub(super) const VOICE: &[Screen] = &[
    screen("settings", &[SETTINGS]),
    screen("settings-menu", &[SETTINGS, DICTATION, MENU]),
    screen("settings-language", &[SETTINGS, Step::Tap(mobile::LANGUAGE), MENU]),
    screen("mic-menu", &[SETTINGS_PICKER, MENU]),
    screen("mic-chosen", &[SETTINGS_PICKER, Step::Choose("iPhone Microphone"), Step::Tap(mobile::PAUSE_MEDIA)]),
    screen("mic-missing-settings", &[SETTINGS_PICKER, CHOOSE_AIRPODS, UNPLUG, Step::Tap(mobile::INPUT), MENU]),
    screen("mic-quick", &[COMPOSER_PICKER, Step::Choose("iPhone Microphone"), HOLD]),
    screen("mic-press-pods", &[COMPOSER_PICKER, CHOOSE_AIRPODS, HOLD]),
    screen("mic-replace", &[COMPOSER_PICKER, CHOOSE_AIRPODS, UNPLUG, MICROPHONE, Step::WaitFor("replace-default")]),
    screen("settings-off", &[Step::Model(Model::Here), Step::Tap("settings"), DICTATION, Step::Choose("Off")]),
    screen("settings-cant", &[Step::Model(Model::CantRun), TURN_ON]),
    screen("settings-asks", &[Step::Model(Model::NoneOfIt), Step::Tap("settings")]),
    screen("settings-mobile-data", &[MOBILE_DATA, TURN_ON, DOWNLOAD_SHEET]),
    screen("settings-waiting", &[MOBILE_DATA, TURN_ON, WAIT_FOR_WIFI, Step::WaitFor(mobile::DOWNLOAD_ON_MOBILE_DATA)]),
    screen("dictation-microphone", &[Step::Model(Model::NoneOfIt), OPEN_CHAT]),
    screen("dictation-offer", &[Step::Model(Model::NoneOfIt), OPEN_CHAT, MICROPHONE, SHEET]),
    screen(
        "dictation",
        &[
            Step::Model(Model::Here),
            READY,
            Step::Tap("composer"),
            Step::Type("In the sidebar, "),
            MICROPHONE,
            Step::Dictate { said: "let the name shrink and keep the badge", shows: "let the name shrink and keep the" },
        ],
    ),
    screen(
        "dictation-nothing-heard",
        &[Step::Model(Model::Here), READY, MICROPHONE, Step::Tap(dictation_ui::STOP), Step::WaitFor("error")],
    ),
    screen("dictation-downloading", &[Step::Model(Model::HalfStalled), ACCEPT_OFFER, MICROPHONE, SHEET]),
    screen("dictation-mobile-data", &[MOBILE_DATA, ACCEPT_OFFER, DOWNLOAD_SHEET]),
    screen("dictation-waiting", &[MOBILE_DATA, ACCEPT_OFFER, WAIT_FOR_WIFI, MICROPHONE, SHEET]),
];
