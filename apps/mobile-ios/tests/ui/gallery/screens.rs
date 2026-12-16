#![cfg(test)]

use spec_screens::{mcp_output, repeated_calls};
use test_hub::TestHub;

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
            Device::Phone => (402.0, 874.0),
            Device::IpadOnItsSide => (1180.0, 820.0),
        }
    }

    pub(super) fn status_bar(self) -> f32 {
        match self {
            Device::Phone => 62.0,
            Device::IpadOnItsSide => 32.0,
        }
    }

    pub(super) fn home_indicator(self) -> f32 {
        match self {
            Device::Phone => 34.0,
            Device::IpadOnItsSide => 20.0,
        }
    }
}

pub(super) struct Screen {
    /// The screen's name, which is also its image's file name in `docs/spec/screens/phone/`.
    pub(super) name: &'static str,
    pub(super) hub: Hub,
    pub(super) steps: &'static [Step],
}

pub(super) enum Hub {
    Unpaired,
    Holds(fn() -> TestHub),
    NeverAnswers,
    Unreachable,
    Older,
}

pub(super) enum Step {
    Tap(&'static str),
    OpenChat(&'static str),
    OpenSubagent(&'static str),
    Type(&'static str),
    PasteScreenshot { caption: &'static str },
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

pub(super) const SCREENS: &[Screen] = &[
    Screen { name: "pairing", hub: Hub::Unpaired, steps: &[] },
    Screen {
        name: "pairing-failed",
        hub: Hub::Unpaired,
        steps: &[Step::Tap("pairing-link"), Step::Type("roundhouse://pair"), Step::Tap("pair")],
    },
    Screen { name: "workspaces", hub: Hub::Holds(worlds::hub), steps: &[] },
    Screen { name: "workspaces-none", hub: Hub::Holds(worlds::empty), steps: &[] },
    Screen {
        name: "hub-switcher",
        hub: Hub::Holds(worlds::hub),
        steps: &[Step::Tap("hubs"), Step::WaitFor("popup-menu")],
    },
    Screen { name: "connecting", hub: Hub::NeverAnswers, steps: &[] },
    Screen { name: "unreachable", hub: Hub::Unreachable, steps: &[] },
    Screen { name: "hub-older", hub: Hub::Older, steps: &[Step::Tap("hub")] },
    Screen { name: "hub-lost", hub: Hub::Holds(worlds::hub), steps: &[Step::LoseTheHub] },
    Screen { name: "chat", hub: Hub::Holds(worlds::hub), steps: &[Step::OpenChat(worlds::FOCUS_ROW)] },
    Screen {
        name: "chat-typing",
        hub: Hub::Holds(worlds::hub),
        steps: &[
            Step::OpenChat(worlds::FOCUS_ROW),
            Step::Tap("composer"),
            Step::Type("And show it in Home too, in the same colours."),
        ],
    },
    Screen {
        name: "chat-paste",
        hub: Hub::Holds(worlds::hub),
        steps: &[
            Step::OpenChat(worlds::FOCUS_ROW),
            Step::PasteScreenshot { caption: "How can we make this easier to read?" },
        ],
    },
    Screen { name: "chat-working", hub: Hub::Holds(worlds::working), steps: &[Step::OpenChat(worlds::FOCUS_ROW)] },
    Screen {
        name: "chat-steering",
        hub: Hub::Holds(worlds::working),
        steps: &[
            Step::OpenChat(worlds::FOCUS_ROW),
            Step::Tap("composer"),
            Step::Type("Keep the old colours for the dark theme."),
        ],
    },
    Screen { name: "goal-blocked", hub: Hub::Holds(worlds::blocked_goal), steps: &[Step::OpenChat(worlds::FOCUS_ROW)] },
    Screen {
        name: "goal-before-reply",
        hub: Hub::Holds(worlds::goal_before_reply),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "goal-before-reply-open",
        hub: Hub::Holds(worlds::goal_before_reply),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW), Step::Tap("open-goal")],
    },
    Screen {
        name: "goal-review",
        hub: Hub::Holds(worlds::goal_to_review),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "goal-history",
        hub: Hub::Holds(worlds::resolved_goal),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "goal-history-open",
        hub: Hub::Holds(worlds::resolved_goal),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW), Step::Tap("call/event/4/0")],
    },
    Screen { name: "goal-met", hub: Hub::Holds(worlds::met_goal), steps: &[Step::OpenChat(worlds::FOCUS_ROW)] },
    Screen { name: "goal", hub: Hub::Holds(worlds::working_with_goal), steps: &[Step::OpenChat(worlds::FOCUS_ROW)] },
    Screen {
        name: "goal-details",
        hub: Hub::Holds(worlds::working_with_goal),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW), Step::Tap("open-goal")],
    },
    Screen {
        name: "steps-collapsed",
        hub: Hub::Holds(worlds::working_with_steps),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "steps-expanded",
        hub: Hub::Holds(worlds::working_with_steps),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW), Step::Tap("steps-toggle")],
    },
    Screen {
        name: "question-in-chat",
        hub: Hub::Holds(worlds::question_in_chat),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "questions-further-up",
        hub: Hub::Holds(worlds::questions_further_up),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen { name: "question", hub: Hub::Holds(worlds::asking), steps: &[Step::OpenChat(worlds::FOCUS_ROW)] },
    Screen {
        name: "tool-mcp-matching",
        hub: Hub::Holds(worlds::mcp_workspace),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW), Step::Tap(mcp_output::CALL)],
    },
    Screen {
        name: "tool-mcp-different",
        hub: Hub::Holds(worlds::mcp_stations),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW), Step::Tap(mcp_output::CALL)],
    },
    Screen {
        name: "tool-repeated",
        hub: Hub::Holds(worlds::repeated_calls),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "tool-repeated-open",
        hub: Hub::Holds(worlds::repeated_calls),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW), Step::Tap(repeated_calls::GROUP)],
    },
    Screen { name: "tool-use", hub: Hub::Holds(worlds::asking_to_run), steps: &[Step::OpenChat(worlds::FOCUS_ROW)] },
    Screen { name: "new-workspace", hub: Hub::Holds(worlds::hub), steps: &[Step::Tap("new-workspace")] },
    Screen {
        name: "new-workspace-agent",
        hub: Hub::Holds(worlds::every_agent),
        steps: &[Step::Tap("new-workspace"), Step::Tap("repo-repo-1"), Step::WaitFor("action-sheet")],
    },
    Screen { name: "model-rerouted", hub: Hub::Holds(worlds::rerouted), steps: &[Step::OpenChat(worlds::FOCUS_ROW)] },
    Screen {
        name: "turn-card-rerouted",
        hub: Hub::Holds(worlds::rerouted),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW), Step::TapStarting("turn-end/")],
    },
    Screen {
        name: "turn-card",
        hub: Hub::Holds(worlds::hub),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW), Step::TapStarting("turn-end/")],
    },
    Screen { name: "workspace-menu", hub: Hub::Holds(worlds::hub), steps: &[Step::PressLong(worlds::FOCUS_ROW)] },
    Screen {
        name: "archive-asks",
        hub: Hub::Holds(worlds::hub),
        steps: &[Step::PressLong(worlds::FOCUS_ROW), Step::Choose("Archive"), Step::WaitFor("action-sheet")],
    },
    Screen {
        name: "renaming",
        hub: Hub::Holds(worlds::hub),
        steps: &[Step::PressLong(worlds::FOCUS_ROW), Step::Choose("Rename…"), Step::WaitFor("renaming")],
    },
    Screen {
        name: "subagent",
        hub: Hub::Holds(worlds::subagents),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW), Step::OpenSubagent("open-subagent/toolu-1")],
    },
    Screen { name: "subagent-line", hub: Hub::Holds(worlds::subagents), steps: &[Step::OpenChat(worlds::FOCUS_ROW)] },
    Screen { name: "roundhouse-links", hub: Hub::Holds(worlds::links), steps: &[Step::OpenChat(worlds::FOCUS_ROW)] },
    Screen { name: "proposal-line", hub: Hub::Holds(worlds::proposing), steps: &[Step::OpenChat(worlds::FOCUS_ROW)] },
    Screen {
        name: "following-several",
        hub: Hub::Holds(worlds::several_follows),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "following-several-open",
        hub: Hub::Holds(worlds::several_follows),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW), Step::Tap("more-follows")],
    },
    Screen {
        name: "started-chat",
        hub: Hub::Holds(super::worlds::chat_start),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "answering-a-proposal",
        hub: Hub::Holds(|| worlds::workspace_start(test_hub::answers::answering)),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "answered-a-proposal",
        hub: Hub::Holds(|| worlds::workspace_start(test_hub::answers::answered)),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "changing-chats",
        hub: Hub::Holds(|| worlds::workspace_start(test_hub::starts::changing_chats)),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "changing-workspaces",
        hub: Hub::Holds(|| worlds::workspace_start(test_hub::starts::changing_workspaces)),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "message-chat",
        hub: Hub::Holds(|| super::worlds::workspace_start(test_hub::starts::messaging)),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "stopped-turn",
        hub: Hub::Holds(|| worlds::workspace_start(test_hub::starts::stopped_turn)),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "stopped-following-chat",
        hub: Hub::Holds(|| super::worlds::workspace_start(test_hub::starts::stopped_following_chat)),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "following-chat",
        hub: Hub::Holds(|| super::worlds::workspace_start(test_hub::starts::following_chat)),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "starting-workspace",
        hub: Hub::Holds(|| super::worlds::workspace_start(test_hub::starts::starting)),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "started-workspace",
        hub: Hub::Holds(|| super::worlds::workspace_start(test_hub::starts::delivered)),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "workspace-start-chat-closed",
        hub: Hub::Holds(|| super::worlds::workspace_start(test_hub::starts::closed)),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "workspace-not-created",
        hub: Hub::Holds(|| super::worlds::workspace_start(test_hub::starts::not_made)),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "following-pull-request",
        hub: Hub::Holds(worlds::following),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "followed-pull-request",
        hub: Hub::Holds(worlds::followed),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "prompts-from-a-chat",
        hub: Hub::Holds(worlds::directed),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "proposal-writing",
        hub: Hub::Holds(worlds::writing),
        steps: &[
            Step::OpenChat(worlds::FOCUS_ROW),
            Step::Tap("open-proposal/8d0c6a5e-proposal"),
            Step::Tap("proposal-written-0"),
            Step::Type("Keep the wait on the dispatcher’s board."),
        ],
    },
    Screen {
        name: "proposal-written",
        hub: Hub::Holds(|| worlds::replied(false)),
        steps: &[
            Step::OpenChat(worlds::FOCUS_ROW),
            Step::Tap("open-proposal/8d0c6a5e-proposal"),
            Step::WaitFor("proposal-answer"),
        ],
    },
    Screen {
        name: "proposal-note-only",
        hub: Hub::Holds(|| worlds::replied(true)),
        steps: &[
            Step::OpenChat(worlds::FOCUS_ROW),
            Step::Tap("open-proposal/8d0c6a5e-proposal"),
            Step::WaitFor("proposal-answer"),
        ],
    },
    Screen {
        name: "proposal",
        hub: Hub::Holds(worlds::proposing),
        steps: &[
            Step::OpenChat(worlds::FOCUS_ROW),
            Step::Tap("open-proposal/8d0c6a5e-proposal"),
            Step::WaitFor("proposal-note"),
        ],
    },
    Screen {
        name: "model-menu",
        hub: Hub::Holds(worlds::hub),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW), Step::Tap("model-picker"), Step::WaitFor("popup-menu")],
    },
    Screen {
        name: "plan-mode",
        hub: Hub::Holds(worlds::planning),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW), Step::WaitFor("plan-texture")],
    },
    Screen {
        name: "chats-menu",
        hub: Hub::Holds(worlds::several_chats),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW), Step::Tap("chats"), Step::WaitFor("popup-menu")],
    },
    Screen {
        name: "chats-menu-agents",
        hub: Hub::Holds(worlds::every_agent),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW), Step::Tap("chats"), Step::WaitFor("popup-menu")],
    },
    Screen {
        name: "copy-menu",
        hub: Hub::Holds(worlds::hub),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW), Step::PressLongNumbered("codeblock")],
    },
    Screen { name: "hub", hub: Hub::Holds(worlds::hub), steps: &[Step::Tap("hub")] },
];

pub(super) const ON_AN_IPAD: &[Screen] = &[
    Screen { name: "ipad-workspaces", hub: Hub::Holds(worlds::hub), steps: &[] },
    Screen { name: "ipad-chat", hub: Hub::Holds(worlds::hub), steps: &[Step::OpenChat(worlds::FOCUS_ROW)] },
];
