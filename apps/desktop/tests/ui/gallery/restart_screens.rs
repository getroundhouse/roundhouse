#![cfg(test)]

use look::Region;

use super::frame::{Frame, TABS_MENU};
use super::screens::FOCUS;
use super::steps::{Screen, Step, Target};
use super::worlds::{agent_in_the_background, agent_running, agent_working, chat_servers_turn_ends};

/// The tab of the screen's other chat, whose agent runs.
const TAB: &str = "chat-chat-7";
const RESTART: Step = Step::ClickItem("Restart agent");
/// The question comes once the hub has refused to stop what the agent is doing without being told to.
const ASKED: Step = Step::WaitFor("restart-agent-act");

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "chat-menu-restart",
        spec: "chats.md",
        world: Some(agent_running),
        frame: TABS_MENU,
        steps: &[Step::Select(FOCUS), Step::RightClick(TAB), Step::PointItem("Restart agent")],
    },
    Screen {
        name: "restart-question-working",
        spec: "chats.md",
        world: Some(agent_working),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::RightClick(TAB), RESTART, ASKED],
    },
    Screen {
        name: "restart-question-background",
        spec: "chats.md",
        world: Some(agent_in_the_background),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::RightClick(TAB), RESTART, ASKED],
    },
    Screen {
        name: "reload-question-working",
        spec: "chats.md",
        world: Some(chat_servers_turn_ends),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            Step::Hover { on: Target::Id("mcp"), shows: Region::ToolServersCard.id() },
            Step::Click("mcp-reload-Brilliant"),
            ASKED,
            // Long enough for the card to close, as the pointer has left it.
            Step::Hover { on: Target::Id("restart-agent-keep"), shows: "restart-agent-act" },
            Step::MoveAway,
        ],
    },
];
