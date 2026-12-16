#![cfg(test)]

use super::frame::{COMPOSER, COMPOSER_MENU, Frame};
use super::screens::FOCUS;
use super::steps::{Screen, Step, Target};
use super::worlds::conversation;

const CONNECTED: Step = Step::Microphones(&["AirPods Pro", "MacBook Pro Microphone", "Studio USB Mic"]);
const UNPLUGGED: Step = Step::Microphones(&["AirPods Pro", "MacBook Pro Microphone"]);
const VOICE: Step = Step::Click("settings-page-voice");
const PICK: Step = Step::Click("settings-microphone");
const LAPTOP: Step = Step::ClickItem("MacBook Pro Microphone");
const USB: Step = Step::ClickItem("Studio USB Mic");
const DRAFT: Step = Step::Type("Can you check the new shortcut?");

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "microphone-menu",
        hub: Some(conversation),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), CONNECTED, Step::OpenSettings, VOICE, PICK],
    },
    Screen {
        name: "microphone-selected",
        hub: Some(conversation),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), CONNECTED, Step::OpenSettings, VOICE, PICK, LAPTOP],
    },
    Screen {
        name: "microphone-disconnected",
        hub: Some(conversation),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            CONNECTED,
            Step::OpenSettings,
            VOICE,
            PICK,
            USB,
            Step::Press("escape"),
            UNPLUGGED,
            Step::OpenSettings,
            VOICE,
            Step::WaitFor("microphone-missing"),
        ],
    },
    Screen {
        name: "microphone-hover",
        hub: Some(conversation),
        frame: COMPOSER,
        steps: &[
            Step::Select(FOCUS),
            Step::ConversationReady,
            CONNECTED,
            DRAFT,
            Step::Hover { on: Target::Id("dictate"), shows: "dictate" },
        ],
    },
    Screen {
        name: "microphone-composer",
        hub: Some(conversation),
        frame: COMPOSER_MENU,
        steps: &[Step::Select(FOCUS), Step::ConversationReady, CONNECTED, DRAFT, Step::RightClick("dictate")],
    },
    Screen {
        name: "microphone-composer-selected",
        hub: Some(conversation),
        frame: COMPOSER_MENU,
        steps: &[
            Step::Select(FOCUS),
            Step::ConversationReady,
            CONNECTED,
            Step::OpenSettings,
            VOICE,
            PICK,
            LAPTOP,
            Step::Press("escape"),
            DRAFT,
            Step::RightClick("dictate"),
        ],
    },
    Screen {
        name: "microphone-reconnect",
        hub: Some(conversation),
        frame: COMPOSER_MENU,
        steps: &[
            Step::Select(FOCUS),
            Step::ConversationReady,
            CONNECTED,
            DRAFT,
            Step::RightClick("dictate"),
            USB,
            UNPLUGGED,
            Step::Click("dictate"),
            Step::WaitFor("dictate"),
        ],
    },
];
