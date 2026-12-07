#![cfg(test)]

use super::screens::{Hub, Model, Screen, Step};
use super::worlds;

pub(super) const VOICE: &[Screen] = &[
    Screen {
        name: "settings",
        hub: Hub::Holds(worlds::hub),
        steps: &[Step::Model(Model::Here), Step::Tap("settings"), TURN_ON, Step::Choose("On"), Step::UntilReady],
    },
    Screen {
        name: "settings-menu",
        hub: Hub::Holds(worlds::hub),
        steps: &[
            Step::Model(Model::Here),
            Step::Tap("settings"),
            TURN_ON,
            Step::Choose("On"),
            Step::UntilReady,
            TURN_ON,
            Step::WaitFor("popup-menu"),
        ],
    },
    Screen {
        name: "settings-language",
        hub: Hub::Holds(worlds::hub),
        steps: &[
            Step::Model(Model::Here),
            Step::Tap("settings"),
            TURN_ON,
            Step::Choose("On"),
            Step::UntilReady,
            Step::Tap(mobile::LANGUAGE),
            Step::WaitFor("popup-menu"),
        ],
    },
    Screen {
        name: "settings-off",
        hub: Hub::Holds(worlds::hub),
        steps: &[Step::Model(Model::Here), Step::Tap("settings"), TURN_ON, Step::Choose("Off")],
    },
    Screen {
        name: "settings-cant",
        hub: Hub::Holds(worlds::hub),
        steps: &[Step::Model(Model::CantRun), Step::Tap("settings"), TURN_ON, Step::Choose("On")],
    },
    Screen {
        name: "settings-asks",
        hub: Hub::Holds(worlds::hub),
        steps: &[Step::Model(Model::NoneOfIt), Step::Tap("settings")],
    },
    Screen {
        name: "settings-mobile-data",
        hub: Hub::Holds(worlds::hub),
        steps: &[
            Step::Model(Model::Half),
            Step::OnMobileData,
            Step::Tap("settings"),
            TURN_ON,
            Step::Choose("On"),
            Step::WaitFor("action-sheet"),
        ],
    },
    Screen {
        name: "settings-waiting",
        hub: Hub::Holds(worlds::hub),
        steps: &[
            Step::Model(Model::Half),
            Step::OnMobileData,
            Step::Tap("settings"),
            TURN_ON,
            Step::Choose("On"),
            Step::Tap("action-sheet-cancel"),
            Step::WaitFor(mobile::DOWNLOAD_ON_MOBILE_DATA),
        ],
    },
    Screen {
        name: "dictation-microphone",
        hub: Hub::Holds(worlds::hub),
        steps: &[Step::Model(Model::NoneOfIt), Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "dictation-offer",
        hub: Hub::Holds(worlds::hub),
        steps: &[Step::Model(Model::NoneOfIt), Step::OpenChat(worlds::FOCUS_ROW), MICROPHONE, Step::WaitFor(SHEET)],
    },
    Screen {
        name: "dictation",
        hub: Hub::Holds(worlds::hub),
        steps: &[
            Step::Model(Model::Here),
            Step::OpenChat(worlds::FOCUS_ROW),
            MICROPHONE,
            Step::Tap(mobile::TURN_ON),
            Step::UntilReady,
            Step::Tap("composer"),
            Step::Type("In the sidebar, "),
            MICROPHONE,
            Step::Dictate { said: "let the name shrink and keep the badge", shows: "let the name shrink and keep the" },
        ],
    },
    Screen {
        name: "dictation-nothing-heard",
        hub: Hub::Holds(worlds::hub),
        steps: &[
            Step::Model(Model::Here),
            Step::OpenChat(worlds::FOCUS_ROW),
            MICROPHONE,
            Step::Tap(mobile::TURN_ON),
            Step::UntilReady,
            MICROPHONE,
            Step::Tap(dictation_ui::STOP),
            Step::WaitFor("error"),
        ],
    },
    Screen {
        name: "dictation-downloading",
        hub: Hub::Holds(worlds::hub),
        steps: &[
            Step::Model(Model::HalfStalled),
            Step::OpenChat(worlds::FOCUS_ROW),
            MICROPHONE,
            Step::Tap(mobile::TURN_ON),
            MICROPHONE,
            Step::WaitFor(SHEET),
        ],
    },
    Screen {
        name: "dictation-mobile-data",
        hub: Hub::Holds(worlds::hub),
        steps: &[
            Step::Model(Model::Half),
            Step::OnMobileData,
            Step::OpenChat(worlds::FOCUS_ROW),
            MICROPHONE,
            Step::Tap(mobile::TURN_ON),
            Step::WaitFor("action-sheet"),
        ],
    },
    Screen {
        name: "dictation-waiting",
        hub: Hub::Holds(worlds::hub),
        steps: &[
            Step::Model(Model::Half),
            Step::OnMobileData,
            Step::OpenChat(worlds::FOCUS_ROW),
            MICROPHONE,
            Step::Tap(mobile::TURN_ON),
            Step::Tap("action-sheet-cancel"),
            MICROPHONE,
            Step::WaitFor(mobile::DOWNLOAD_ON_MOBILE_DATA),
        ],
    },
];

/// Opens Dictation's choices in Settings.
const TURN_ON: Step = Step::Tap(mobile::DICTATION);
const MICROPHONE: Step = Step::Tap(mobile::MICROPHONE);
const SHEET: &str = "dictation-sheet";
