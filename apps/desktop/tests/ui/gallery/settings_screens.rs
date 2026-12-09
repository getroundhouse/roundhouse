#![cfg(test)]

use client_core::fake_hub::World;
use desktop::dictating::{DELETE, DELETE_RECORDINGS, RETRY, STATUS};
use look::Region;

use super::frame::Frame;
use super::screens::FOCUS;
use super::steps::{Screen, Step, Target};
use super::worlds::{accounts, automatic, conversation, none_found, reserves};

const FIND: &str = "secondary-f";

const AGENTS: Step = Step::Click("settings-page-agents");

const VOICE: Step = Step::Click("settings-page-voice");

const DICTATION: Step = Step::Click("settings-dictation");
const ON: Step = Step::ClickItem("On");
const OFF: Step = Step::ClickItem("Off");

const RECORDINGS_BYTES: u64 = 2_640_000_000;

const TOKEN: &str = "a-made-up-token";

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "settings-search",
        world: Some(conversation),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, Step::Press(FIND), Step::Type("sound")],
    },
    Screen {
        name: "settings-nothing-found",
        world: Some(conversation),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, Step::Press(FIND), Step::Type("zebra")],
    },
    Screen {
        name: "settings-agents",
        world: Some(accounts),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, AGENTS],
    },
    Screen {
        name: "settings-agents-default-picker",
        world: Some(accounts),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, AGENTS, Step::Click("account-default-claude")],
    },
    Screen {
        name: "settings-agents-automatic",
        world: Some(automatic),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, AGENTS],
    },
    Screen {
        name: "settings-agents-default-ended",
        world: Some(default_ended),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, AGENTS],
    },
    Screen {
        name: "settings-agents-none-found",
        world: Some(none_found),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, AGENTS],
    },
    Screen {
        name: "settings-agents-connecting",
        world: Some(none_found),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            AGENTS,
            Step::Click("accounts-connect"),
            Step::Type(TOKEN),
            Step::Click("accounts-name"),
            Step::Type("Build machines"),
        ],
    },
    Screen {
        name: "settings-agents-menu",
        world: Some(accounts),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, AGENTS, Step::Click("account-more-claude-login-0002")],
    },
    Screen {
        name: "settings-agents-disconnect",
        world: Some(accounts),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            AGENTS,
            Step::Click("account-more-claude-login-0002"),
            Step::ClickItem("Disconnect"),
            Step::WaitFor("disconnect-agent-account-act"),
        ],
    },
    Screen {
        name: "settings-agents-card",
        world: Some(accounts),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            AGENTS,
            Step::Hover { on: Target::Id("account-claude-login-0001"), shows: Region::AccountCard.id() },
        ],
    },
    Screen {
        name: "settings-agents-renewing",
        world: Some(accounts),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            AGENTS,
            Step::Click("account-more-claude-login-0002"),
            Step::ClickItem("Renew"),
            Step::Type(TOKEN),
        ],
    },
    Screen {
        name: "settings-agents-reserving",
        world: Some(reserves),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            AGENTS,
            Step::Click("account-more-claude-login-0001"),
            Step::ClickItem("Reserve usage…"),
            Step::WaitFor("reserve-panel"),
        ],
    },
    Screen {
        name: "settings-agents-in-reserve",
        world: Some(reserves),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            AGENTS,
            Step::Hover { on: Target::Id("account-claude-login-0002"), shows: Region::AccountCard.id() },
        ],
    },
    Screen {
        name: "settings-voice",
        world: Some(conversation),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, VOICE, Step::WaitFor("settings-speech-speed")],
    },
    Screen {
        name: "settings-voice-failed",
        world: Some(conversation),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::FailVoiceDownload,
            Step::OpenSettings,
            VOICE,
            Step::ScrollToTheEnd("settings-body"),
            Step::WaitFor(desktop::conversing::SPEECH_RETRY),
        ],
    },
    Screen {
        name: "settings-dictation-downloading",
        world: Some(conversation),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::StallDictationDownload,
            Step::OpenSettings,
            VOICE,
            DICTATION,
            ON,
            Step::WaitFor(STATUS),
        ],
    },
    Screen {
        name: "settings-dictation-kept",
        world: Some(conversation),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::DictationModelHere,
            Step::OpenSettings,
            VOICE,
            DICTATION,
            OFF,
            Step::WaitFor(DELETE),
        ],
    },
    Screen {
        name: "settings-dictation-ready",
        world: Some(conversation),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::DictationModelHere,
            Step::OpenSettings,
            VOICE,
            DICTATION,
            ON,
            Step::WaitFor(DELETE),
        ],
    },
    Screen {
        name: "settings-dictation-failed",
        world: Some(conversation),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::FailDictationDownload,
            Step::OpenSettings,
            VOICE,
            DICTATION,
            ON,
            Step::WaitFor(RETRY),
        ],
    },
    Screen {
        name: "settings-recordings",
        world: Some(conversation),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::KeepRecordings { taking_bytes: RECORDINGS_BYTES },
            Step::OpenSettings,
            VOICE,
            Step::ScrollToTheEnd("settings-body"),
            Step::WaitFor(DELETE_RECORDINGS),
        ],
    },
    Screen {
        name: "settings-recordings-deleting",
        world: Some(conversation),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::KeepRecordings { taking_bytes: RECORDINGS_BYTES },
            Step::OpenSettings,
            VOICE,
            Step::ScrollToTheEnd("settings-body"),
            Step::Click(DELETE_RECORDINGS),
            Step::WaitFor("recordings-delete-act"),
        ],
    },
];

fn default_ended() -> World {
    let mut world = accounts();
    world.account_defaults[0].account = "claude-login-0003".into();
    world
}
