use super::screens::{Hub, Model, Screen, Step};
use super::worlds;

const fn voice(name: &'static str, steps: &'static [Step]) -> Screen {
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
const KEPT: Step = Step::Sequence(&[SETTINGS, Step::Tap(mobile::KEEP_RECORDINGS), Step::Recordings(42_000_000)]);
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
    voice("settings", &[SETTINGS]),
    voice("settings-recordings", &[KEPT]),
    voice(
        "settings-delete-recordings",
        &[KEPT, Step::Tap(client_ui::recordings::DELETE), Step::WaitFor("action-sheet")],
    ),
    voice("settings-menu", &[SETTINGS, DICTATION, MENU]),
    voice("settings-language", &[SETTINGS, Step::Tap(mobile::LANGUAGE), MENU]),
    voice("mic-menu", &[SETTINGS_PICKER, MENU]),
    voice("mic-chosen", &[SETTINGS_PICKER, Step::Choose("iPhone Microphone"), Step::Tap(mobile::PAUSE_MEDIA)]),
    voice("mic-missing-settings", &[SETTINGS_PICKER, CHOOSE_AIRPODS, UNPLUG, Step::Tap(mobile::INPUT), MENU]),
    voice("mic-quick", &[COMPOSER_PICKER, Step::Choose("iPhone Microphone"), HOLD]),
    voice("mic-press-pods", &[COMPOSER_PICKER, CHOOSE_AIRPODS, HOLD]),
    voice("settings-off", &[Step::Model(Model::Here), Step::Tap("settings"), DICTATION, Step::Choose("Off")]),
    voice("settings-cant", &[Step::Model(Model::CantRun), TURN_ON]),
    voice("settings-asks", &[Step::Model(Model::NoneOfIt), Step::Tap("settings")]),
    voice("settings-mobile-data", &[MOBILE_DATA, TURN_ON, DOWNLOAD_SHEET]),
    voice("settings-waiting", &[MOBILE_DATA, TURN_ON, WAIT_FOR_WIFI, Step::WaitFor(mobile::DOWNLOAD_ON_MOBILE_DATA)]),
    voice("dictation-microphone", &[Step::Model(Model::NoneOfIt), OPEN_CHAT]),
    voice("dictation-offer", &[Step::Model(Model::NoneOfIt), OPEN_CHAT, MICROPHONE, SHEET]),
    voice(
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
    voice(
        "dictation-nothing-heard",
        &[Step::Model(Model::Here), READY, MICROPHONE, Step::Tap(dictation_ui::STOP), Step::WaitFor("error")],
    ),
    voice("dictation-downloading", &[Step::Model(Model::HalfStalled), ACCEPT_OFFER, MICROPHONE, SHEET]),
    voice("dictation-mobile-data", &[MOBILE_DATA, ACCEPT_OFFER, DOWNLOAD_SHEET]),
    voice("dictation-waiting", &[MOBILE_DATA, ACCEPT_OFFER, WAIT_FOR_WIFI, MICROPHONE, SHEET]),
];
