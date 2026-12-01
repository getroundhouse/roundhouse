#![cfg(test)]

use client_core::fake_hub::World;

use super::worlds;

/// Sizes in points, with the safe area as iOS 27 gives an app.
#[derive(Clone, Copy)]
pub(super) enum Device {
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
    /// The screen's name, which is also its image's file name in `docs/spec/screens/phone/`.
    pub(super) name: &'static str,
    /// The spec's file in `docs/spec/` that shows it.
    pub(super) spec: &'static str,
    pub(super) hub: Hub,
    pub(super) steps: &'static [Step],
}

pub(super) enum Hub {
    Unpaired,
    Holds(fn() -> World),
    NeverAnswers,
    Unreachable,
    Older,
}

pub(super) enum Step {
    Tap(&'static str),
    OpenChat(&'static str),
    OpenSubagent(&'static str),
    Type(&'static str),
    OpenLink(fn() -> String),
    WaitFor(&'static str),
    PressLong(&'static str),
    PressLongNumbered(&'static str),
    Choose(&'static str),
    TapStarting(&'static str),
    LoseTheHub,
    Model(Model),
    OnMobileData,
    UntilReady,
    Dictate { said: &'static str, shows: &'static str },
}

/// Every word a screen dictates, which the stand-in for dictation's model hears.
pub(super) const SCRIPT: &[&str] = &["let", "the", "name", "shrink", "and", "keep", "badge"];

pub(super) enum Model {
    Here,
    Half,
    /// The rest from a server that sends none of it, so its download gets no further.
    HalfStalled,
    NoneOfIt,
    CantRun,
}

pub(super) const SPEC: &str = "mobile.md";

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
        name: "plan-mode",
        spec: SPEC,
        hub: Hub::Holds(worlds::planning),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW), Step::WaitFor("plan-texture")],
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
];

pub(super) const ON_AN_IPAD: &[Screen] = &[
    Screen { name: "ipad-workspaces", spec: SPEC, hub: Hub::Holds(worlds::hub), steps: &[] },
    Screen { name: "ipad-chat", spec: SPEC, hub: Hub::Holds(worlds::hub), steps: &[Step::OpenChat(worlds::FOCUS_ROW)] },
];
