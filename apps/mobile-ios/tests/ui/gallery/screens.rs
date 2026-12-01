//! The screens the phone's gallery draws: what the hub holds for each, from `worlds.rs`, and what to do in the app
//! before its picture is taken.

#![cfg(test)]

use client_core::fake_hub::World;

use super::worlds;

/// What a screen is drawn on: the size of its screen, in points, and what of it the status bar and the home indicator
/// are drawn over, as iOS 27 gives an app its safe area.
#[derive(Clone, Copy)]
pub(super) enum Device {
    /// An iPhone, upright.
    Phone,
    /// An 11-inch iPad on its side, as it sits in a keyboard case.
    IpadOnItsSide,
}

impl Device {
    pub(super) fn size(self) -> (f32, f32) {
        match self {
            Device::Phone => (402., 874.),
            Device::IpadOnItsSide => (1180., 820.),
        }
    }

    pub(super) fn status_bar(self) -> f32 {
        match self {
            Device::Phone => 62.,
            Device::IpadOnItsSide => 32.,
        }
    }

    pub(super) fn home_indicator(self) -> f32 {
        match self {
            Device::Phone => 34.,
            Device::IpadOnItsSide => 20.,
        }
    }
}

pub(super) struct Screen {
    /// Also the image's file name, in `docs/spec/screens/phone/`.
    pub(super) name: &'static str,
    /// The spec's file for the area it's about, in `docs/spec/`, which shows it beside the rules it goes with.
    pub(super) spec: &'static str,
    pub(super) hub: Hub,
    pub(super) steps: &'static [Step],
}

/// The hub a screen's phone has, if any.
pub(super) enum Hub {
    /// The phone has never paired.
    Unpaired,
    /// Paired with a hub that holds this.
    Holds(fn() -> World),
    /// Paired with a hub that takes the connection and says nothing more, so the phone stays connecting.
    NeverAnswers,
    /// Paired with a hub the phone can't reach, as off its network.
    Unreachable,
    /// Paired with a hub that's older than the app, across a protocol break.
    Older,
}

/// Something to do in the app once it has opened, each done once the one before it has finished.
pub(super) enum Step {
    /// Taps something, by its ID, once it's drawn.
    Tap(&'static str),
    /// Taps a workspace's row, by its ID, and waits for its chat to load.
    OpenChat(&'static str),
    /// Taps the Open on a subagent's line in the chat, by its ID, and waits for the subagent's work to load.
    OpenSubagent(&'static str),
    /// Types this where focus is, as the on-screen keyboard does.
    Type(&'static str),
    /// Opens a pairing link, as the Camera app does after scanning a hub's QR code.
    OpenLink(fn() -> String),
    /// Waits for the element with this ID to be drawn.
    WaitFor(&'static str),
    /// Holds a finger on something, by its ID, until its menu opens, then lets go.
    PressLong(&'static str),
    /// Holds a finger on the first thing drawn whose ID is this name and a number, such as a code block, which the
    /// kit numbers by where it starts in its text, until its menu opens, then lets go.
    PressLongNumbered(&'static str),
    /// Taps the row with this label in the menu that's open.
    Choose(&'static str),
    /// Taps the first element whose ID starts with this, for one a screen can't know the whole ID of, such as a part
    /// of the transcript, whose ID ends with its item's.
    TapStarting(&'static str),
    /// Has the hub stop being reachable, and the app find that out.
    LoseTheHub,
    /// Gives dictation a made-up model as big as the real one, with as much of it here as this says.
    Model(Model),
    /// Has the phone move to mobile data.
    OnMobileData,
    /// Waits for dictation's model to be ready.
    UntilReady,
}

/// How much of dictation's made-up model is on the phone, or that the phone can't run it.
pub(super) enum Model {
    Here,
    Half,
    NoneOfIt,
    CantRun,
}

const SPEC: &str = "mobile.md";

pub(super) const SCREENS: &[Screen] = &[
    Screen { name: "pairing", spec: SPEC, hub: Hub::Unpaired, steps: &[] },
    Screen {
        name: "pairing-failed",
        spec: SPEC,
        hub: Hub::Unpaired,
        steps: &[Step::Tap("pairing-link"), Step::Type("roundhouse://pair"), Step::Tap("pair")],
    },
    Screen {
        name: "pairing-another",
        spec: SPEC,
        hub: Hub::Holds(worlds::hub),
        steps: &[Step::OpenLink(worlds::link_to_another_hub), Step::WaitFor("confirm-pair")],
    },
    Screen { name: "workspaces", spec: SPEC, hub: Hub::Holds(worlds::hub), steps: &[] },
    Screen { name: "workspaces-none", spec: SPEC, hub: Hub::Holds(worlds::empty), steps: &[] },
    Screen { name: "connecting", spec: SPEC, hub: Hub::NeverAnswers, steps: &[] },
    Screen { name: "unreachable", spec: SPEC, hub: Hub::Unreachable, steps: &[] },
    Screen { name: "hub-older", spec: SPEC, hub: Hub::Older, steps: &[Step::Tap("hub")] },
    Screen { name: "hub-lost", spec: SPEC, hub: Hub::Holds(worlds::hub), steps: &[Step::LoseTheHub] },
    Screen { name: "chat", spec: SPEC, hub: Hub::Holds(worlds::hub), steps: &[Step::OpenChat(worlds::FOCUS_ROW)] },
    Screen {
        name: "chat-typing",
        spec: SPEC,
        hub: Hub::Holds(worlds::hub),
        steps: &[
            Step::OpenChat(worlds::FOCUS_ROW),
            Step::Tap("composer"),
            Step::Type("And show it in Home too, in the same colours."),
        ],
    },
    Screen {
        name: "chat-working",
        spec: SPEC,
        hub: Hub::Holds(worlds::working),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "chat-steering",
        spec: SPEC,
        hub: Hub::Holds(worlds::working),
        steps: &[
            Step::OpenChat(worlds::FOCUS_ROW),
            Step::Tap("composer"),
            Step::Type("Keep the old colours for the dark theme."),
        ],
    },
    Screen {
        name: "steps-collapsed",
        spec: SPEC,
        hub: Hub::Holds(worlds::working_with_steps),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "steps-expanded",
        spec: SPEC,
        hub: Hub::Holds(worlds::working_with_steps),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW), Step::Tap("steps-toggle")],
    },
    Screen {
        name: "question",
        spec: SPEC,
        hub: Hub::Holds(worlds::asking),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "tool-use",
        spec: SPEC,
        hub: Hub::Holds(worlds::asking_to_run),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen { name: "new-workspace", spec: SPEC, hub: Hub::Holds(worlds::hub), steps: &[Step::Tap("new-workspace")] },
    Screen {
        name: "turn-card",
        spec: SPEC,
        hub: Hub::Holds(worlds::hub),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW), Step::TapStarting("turn-end/")],
    },
    Screen {
        name: "workspace-menu",
        spec: SPEC,
        hub: Hub::Holds(worlds::hub),
        steps: &[Step::PressLong(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "archive-asks",
        spec: SPEC,
        hub: Hub::Holds(worlds::hub),
        steps: &[Step::PressLong(worlds::FOCUS_ROW), Step::Choose("Archive"), Step::WaitFor("action-sheet")],
    },
    Screen {
        name: "renaming",
        spec: SPEC,
        hub: Hub::Holds(worlds::hub),
        steps: &[Step::PressLong(worlds::FOCUS_ROW), Step::Choose("Rename…"), Step::WaitFor("renaming")],
    },
    Screen {
        name: "subagent",
        spec: SPEC,
        hub: Hub::Holds(worlds::subagents),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW), Step::OpenSubagent("open-subagent/toolu-1")],
    },
    Screen {
        name: "proposal",
        spec: SPEC,
        hub: Hub::Holds(worlds::proposing),
        steps: &[
            Step::OpenChat(worlds::FOCUS_ROW),
            Step::Tap("open-proposal/8d0c6a5e-proposal"),
            Step::WaitFor("proposal-note"),
        ],
    },
    Screen {
        name: "model-menu",
        spec: SPEC,
        hub: Hub::Holds(worlds::hub),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW), Step::Tap("model-picker"), Step::WaitFor("popup-menu")],
    },
    Screen {
        name: "chats-menu",
        spec: SPEC,
        hub: Hub::Holds(worlds::several_chats),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW), Step::Tap("chats"), Step::WaitFor("popup-menu")],
    },
    Screen {
        name: "copy-menu",
        spec: SPEC,
        hub: Hub::Holds(worlds::hub),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW), Step::PressLongNumbered("codeblock")],
    },
    Screen { name: "hub", spec: SPEC, hub: Hub::Holds(worlds::hub), steps: &[Step::Tap("hub")] },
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
];

/// Opens Dictation's choices in Settings.
const TURN_ON: Step = Step::Tap(mobile::DICTATION);

/// The screens drawn on an iPad, which shows the phone's at its own size.
pub(super) const ON_AN_IPAD: &[Screen] = &[
    Screen { name: "ipad-workspaces", spec: SPEC, hub: Hub::Holds(worlds::hub), steps: &[] },
    Screen { name: "ipad-chat", spec: SPEC, hub: Hub::Holds(worlds::hub), steps: &[Step::OpenChat(worlds::FOCUS_ROW)] },
];
