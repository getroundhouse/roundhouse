#![cfg(test)]

use look::Region;

use super::frame::{CONTEXT, Frame, Part, TOOL_SERVERS};
use super::screens::FOCUS;
use super::steps::{Screen, Step, Target};
use super::worlds::{
    chat_servers, chat_servers_background, chat_servers_edited, chat_servers_to_sign_in_to, chat_servers_turn_ends,
    chat_servers_wanting_more_access, context, context_capped, context_held_login, context_in_reserve,
    context_placed_automatically, context_to_move, context_with_a_models_limit, context_without_limits,
    every_account_out, needs_an_account, tool_sign_in_refused,
};

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "mcp-servers",
        world: Some(chat_servers),
        frame: TOOL_SERVERS,
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            Step::Hover { on: Target::Id("mcp"), shows: Region::ToolServersCard.id() },
        ],
    },
    Screen {
        name: "mcp-servers-turn-ends",
        world: Some(chat_servers_turn_ends),
        frame: TOOL_SERVERS,
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            Step::Hover { on: Target::Id("mcp"), shows: Region::ToolServersCard.id() },
        ],
    },
    Screen {
        name: "mcp-servers-background",
        world: Some(chat_servers_background),
        frame: TOOL_SERVERS,
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            Step::Hover { on: Target::Id("mcp"), shows: Region::ToolServersCard.id() },
        ],
    },
    Screen {
        name: "mcp-servers-sign-in",
        world: Some(chat_servers_to_sign_in_to),
        frame: TOOL_SERVERS,
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            Step::Hover { on: Target::Id("mcp"), shows: Region::ToolServersCard.id() },
        ],
    },
    Screen {
        name: "mcp-servers-reload",
        world: Some(chat_servers_to_sign_in_to),
        frame: TOOL_SERVERS,
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            Step::Hover { on: Target::Id("mcp"), shows: Region::ToolServersCard.id() },
            Step::Point("mcp-hubs-1"),
        ],
    },
    Screen {
        name: "mcp-servers-signing-in",
        world: Some(chat_servers_to_sign_in_to),
        frame: TOOL_SERVERS,
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            Step::Hover { on: Target::Id("mcp"), shows: Region::ToolServersCard.id() },
            Step::Click("mcp-sign-in-linear"),
            Step::Point("mcp"),
        ],
    },
    Screen {
        name: "mcp-servers-sign-in-refused",
        world: Some(tool_sign_in_refused),
        frame: TOOL_SERVERS,
        steps: &[
            Step::Select(FOCUS),
            Step::Hover { on: Target::Id("mcp"), shows: Region::ToolServersCard.id() },
            Step::Click("mcp-sign-in-linear"),
            Step::WaitFor("mcp-why"),
            Step::Point("mcp"),
        ],
    },
    Screen {
        name: "mcp-servers-more-access",
        world: Some(chat_servers_wanting_more_access),
        frame: TOOL_SERVERS,
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            Step::Hover { on: Target::Id("mcp"), shows: Region::ToolServersCard.id() },
        ],
    },
    Screen {
        name: "mcp-servers-edited",
        world: Some(chat_servers_edited),
        frame: TOOL_SERVERS,
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            Step::Hover { on: Target::Id("mcp"), shows: Region::ToolServersCard.id() },
        ],
    },
    Screen {
        name: "context",
        world: Some(context),
        frame: CONTEXT,
        // The bars come once the hub has said what's left of the limits, which the picture is taken with.
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            Step::Hover { on: Target::Id("context"), shows: Region::ContextCard.id() },
        ],
    },
    Screen {
        name: "context-capped",
        world: Some(context_capped),
        frame: CONTEXT,
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            Step::Hover { on: Target::Id("context"), shows: Region::ContextCard.id() },
        ],
    },
    Screen {
        name: "context-account",
        world: Some(context_without_limits),
        // What the hover waits for is the bottom of the context card, so the frame names the whole card.
        frame: CONTEXT,
        steps: &[Step::Select(FOCUS), Step::Hover { on: Target::Id("context"), shows: "account" }],
    },
    Screen {
        name: "context-held-login",
        world: Some(context_held_login),
        frame: CONTEXT,
        steps: &[Step::Select(FOCUS), Step::Hover { on: Target::Id("context"), shows: "account" }],
    },
    Screen {
        name: "usage",
        world: Some(context),
        frame: Frame::Around(Part::Region(Region::Composer), &[Part::Region(Region::UsageCard)]),
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            Step::Hover { on: Target::Id("usage"), shows: Region::UsageCard.id() },
        ],
    },
    Screen {
        name: "usage-model-limit",
        world: Some(context_with_a_models_limit),
        frame: Frame::Around(Part::Region(Region::Composer), &[Part::Region(Region::UsageCard)]),
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            Step::Hover { on: Target::Id("usage"), shows: Region::UsageCard.id() },
        ],
    },
    Screen {
        name: "usage-move",
        world: Some(context_to_move),
        frame: Frame::Around(Part::Region(Region::Composer), &[Part::Region(Region::UsageCard)]),
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            Step::Hover { on: Target::Id("usage"), shows: Region::UsageCard.id() },
        ],
    },
    Screen {
        name: "usage-move-menu",
        world: Some(context_to_move),
        frame: Frame::Around(Part::Region(Region::Composer), &[Part::Region(Region::UsageCard), Part::Menu]),
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            Step::Hover { on: Target::Id("usage"), shows: Region::UsageCard.id() },
            Step::Click("account-move"),
        ],
    },
    Screen {
        name: "usage-chosen-automatically",
        world: Some(context_placed_automatically),
        frame: Frame::Around(Part::Region(Region::Composer), &[Part::Region(Region::UsageCard)]),
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            Step::Hover { on: Target::Id("usage"), shows: Region::UsageCard.id() },
        ],
    },
    Screen {
        name: "usage-in-reserve",
        world: Some(context_in_reserve),
        frame: Frame::Around(
            Part::Region(Region::ReserveLine),
            &[Part::Region(Region::Composer), Part::Region(Region::UsageCard)],
        ),
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            Step::Hover { on: Target::Id("usage"), shows: Region::UsageCard.id() },
        ],
    },
    Screen {
        name: "reserve-line",
        world: Some(context_in_reserve),
        frame: Frame::Around(Part::Region(Region::ReserveLine), &[Part::Region(Region::Composer), Part::Menu]),
        steps: &[Step::Select(FOCUS), Step::WaitFor("usage"), Step::Click("reserve-move")],
    },
    Screen {
        name: "chat-needs-an-account",
        world: Some(needs_an_account),
        frame: Frame::Around(Part::Region(Region::AccountWait), &[Part::Region(Region::Composer)]),
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "chat-needs-an-account-every-one-out",
        world: Some(every_account_out),
        frame: Frame::Around(Part::Region(Region::AccountWait), &[Part::Region(Region::Composer)]),
        steps: &[Step::Select(FOCUS)],
    },
];
