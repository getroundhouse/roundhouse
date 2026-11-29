//! More of Settings' screens, each of a state its rules in `settings.md` say, apart from the rest in `screens.rs` only
//! to keep each list a readable length.

#![cfg(test)]

use desktop::dictating::{DELETE, DELETE_RECORDINGS, RETRY, STATUS};
use look::Region;

use super::frame::Frame;
use super::screens::FOCUS;
use super::steps::{Screen, Step, Target};
use super::worlds::{accounts, automatic, conversation, none_found, reserves};
use client_core::fake_hub::World;

/// What puts the cursor in Settings' search.
const FIND: &str = "secondary-f";

/// Shows Agents, once Settings is open.
const AGENTS: Step = Step::Click("settings-page-agents");

/// Shows Voice, where dictation and speech are, once Settings is open.
const VOICE: Step = Step::Click("settings-page-voice");

/// Opens Dictation's choices, once Voice shows, for [`ON`] or [`OFF`] to choose from.
const DICTATION: Step = Step::Click("settings-dictation");
const ON: Step = Step::ClickItem("On");
const OFF: Step = Step::ClickItem("Off");

/// How much room a few weeks' recordings take.
const RECORDINGS_BYTES: u64 = 2_640_000_000;

/// A token pasted into the panel, which is plainly made up.
const TOKEN: &str = "a-made-up-token";

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "settings-search",
        spec: "settings.md",
        world: Some(conversation),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, Step::Press(FIND), Step::Type("sound")],
    },
    Screen {
        name: "settings-nothing-found",
        spec: "settings.md",
        world: Some(conversation),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, Step::Press(FIND), Step::Type("zebra")],
    },
    Screen {
        name: "settings-agents",
        spec: "settings.md",
        world: Some(accounts),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, AGENTS],
    },
    Screen {
        name: "settings-agents-default-picker",
        spec: "settings.md",
        world: Some(accounts),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, AGENTS, Step::Click("account-default-claude")],
    },
    Screen {
        name: "settings-agents-automatic",
        spec: "settings.md",
        world: Some(automatic),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, AGENTS],
    },
    Screen {
        name: "settings-agents-default-ended",
        spec: "settings.md",
        world: Some(default_ended),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, AGENTS],
    },
    Screen {
        name: "settings-agents-none-found",
        spec: "settings.md",
        world: Some(none_found),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, AGENTS],
    },
    Screen {
        name: "settings-agents-connecting",
        spec: "settings.md",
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
        spec: "settings.md",
        world: Some(accounts),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, AGENTS, Step::Click("account-more-claude-login-0002")],
    },
    Screen {
        name: "settings-agents-disconnect",
        spec: "settings.md",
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
        spec: "settings.md",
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
        spec: "settings.md",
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
        spec: "settings.md",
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
        spec: "settings.md",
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
        spec: "settings.md",
        world: Some(conversation),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, VOICE, Step::WaitFor("settings-speech-speed")],
    },
    Screen {
        name: "settings-dictation-downloading",
        spec: "settings.md",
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
        spec: "settings.md",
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
        spec: "settings.md",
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
        spec: "settings.md",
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
        spec: "settings.md",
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
        spec: "settings.md",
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
