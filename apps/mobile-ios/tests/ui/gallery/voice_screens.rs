//! The screens of what the phone holds for dictation: Settings' Voice section, and the composer's microphone, its
//! sheet and dictating, each drawn with a made-up model and a stand-in for it.

#![cfg(test)]

use super::screens::{Hub, Model, SPEC, Screen, Step};
use super::worlds;

pub(super) const VOICE: &[Screen] = &[
    Screen {
        name: "settings",
        spec: SPEC,
        hub: Hub::Holds(worlds::hub),
        steps: &[Step::Model(Model::Here), Step::Tap("settings"), TURN_ON, Step::Choose("On"), Step::UntilReady],
    },
    Screen {
        name: "settings-menu",
        spec: SPEC,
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
        spec: SPEC,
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
        spec: SPEC,
        hub: Hub::Holds(worlds::hub),
        steps: &[Step::Model(Model::Here), Step::Tap("settings"), TURN_ON, Step::Choose("Off")],
    },
    Screen {
        name: "settings-cant",
        spec: SPEC,
        hub: Hub::Holds(worlds::hub),
        steps: &[Step::Model(Model::CantRun), Step::Tap("settings"), TURN_ON, Step::Choose("On")],
    },
    Screen {
        name: "settings-asks",
        spec: SPEC,
        hub: Hub::Holds(worlds::hub),
        steps: &[Step::Model(Model::NoneOfIt), Step::Tap("settings")],
    },
    Screen {
        name: "settings-mobile-data",
        spec: SPEC,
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
        spec: SPEC,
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
        spec: SPEC,
        hub: Hub::Holds(worlds::hub),
        steps: &[Step::Model(Model::NoneOfIt), Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "dictation-offer",
        spec: SPEC,
        hub: Hub::Holds(worlds::hub),
        steps: &[Step::Model(Model::NoneOfIt), Step::OpenChat(worlds::FOCUS_ROW), MICROPHONE, Step::WaitFor(SHEET)],
    },
    Screen {
        name: "dictation",
        spec: SPEC,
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
        spec: SPEC,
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
        spec: SPEC,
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
        spec: SPEC,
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
        spec: SPEC,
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
/// The composer's microphone.
const MICROPHONE: Step = Step::Tap(mobile::MICROPHONE);
/// The sheet the microphone opens until dictation is ready.
const SHEET: &str = "dictation-sheet";
