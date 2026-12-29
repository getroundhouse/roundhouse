use look::Region;
use protocol::capability::setup::ServerState::{Connected, Failed, Starting};
use test_hub::TestHub;

use super::frame::{CONTEXT, Frame, Part, TOOL_SERVERS};
use super::screens::FOCUS;
use super::steps::{Screen, Step, Target};
use super::worlds::chat_servers::{claude_tools, connecting, reloaded, reloading, starting_sign_in};
use super::worlds::{
    chat_servers, chat_servers_background, chat_servers_edited, chat_servers_to_sign_in_to, chat_servers_turn_ends,
    chat_servers_wanting_more_access, context, context_capped, context_held_login, context_in_reserve,
    context_placed_automatically, context_to_move, context_with_a_models_limit, context_without_limits,
    every_account_out, needs_an_account, tool_sign_in_refused,
};

const CARD: Frame = Frame::Around(Part::Region(Region::ToolServersCard), &[]);
const OPEN: Step = Step::Hover { on: Target::Id("mcp"), shows: Region::ToolServersCard.id() };
const FIGMA: Step = Step::Click("mcp-hubs-0");

const fn servers(name: &'static str, hub: fn() -> TestHub) -> Screen {
    Screen { name, hub: Some(hub), frame: CARD, steps: &[Step::Select(FOCUS), Step::WaitFor("usage"), OPEN] }
}

const fn tools(name: &'static str, hub: fn() -> TestHub) -> Screen {
    Screen {
        name,
        hub: Some(hub),
        frame: CARD,
        steps: &[Step::Select(FOCUS), Step::WaitFor("usage"), OPEN, FIGMA, Step::WaitFor("mcp-tools"), Step::MoveAway],
    }
}

pub(crate) const SCREENS: &[Screen] = &[
    servers("mcp-servers-waiting", || connecting(None, Failed)),
    servers("mcp-servers-connecting", || connecting(None, Starting)),
    servers("mcp-servers-connected", || connecting(None, Connected)),
    servers("mcp-servers-failed", || connecting(Some(Failed), Failed)),
    servers("mcp-servers-retrying", || connecting(Some(Starting), Starting)),
    servers("mcp-servers-retried", || connecting(Some(Connected), Connected)),
    servers("mcp-servers-deferred", || claude_tools(true)),
    tools("mcp-tools-deferred", || claude_tools(true)),
    tools("mcp-tools-reload", || claude_tools(false)),
    Screen {
        name: "mcp-tools-reloading",
        hub: Some(|| claude_tools(false)),
        frame: CARD,
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            OPEN,
            FIGMA,
            Step::WaitFor("mcp-tools"),
            Step::Click("mcp-reload-Figma"),
            Step::ChangeHub(reloading),
            Step::WaitFor("mcp-reloading"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "mcp-tools-next-turn",
        hub: Some(|| claude_tools(false)),
        frame: CARD,
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            OPEN,
            FIGMA,
            Step::WaitFor("mcp-tools"),
            Step::Click("mcp-reload-Figma"),
            Step::ChangeHub(reloading),
            Step::WaitFor("mcp-reloading"),
            Step::ChangeHub(reloaded),
            Step::WaitFor("mcp-next-turn"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "mcp-servers",
        hub: Some(chat_servers),
        frame: TOOL_SERVERS,
        steps: &[Step::Select(FOCUS), Step::WaitFor("usage"), OPEN],
    },
    Screen {
        name: "mcp-tools",
        hub: Some(chat_servers),
        frame: CARD,
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            OPEN,
            Step::Click("mcp-built-in-0"),
            Step::WaitFor("mcp-tools"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "mcp-tool-names",
        hub: Some(chat_servers),
        frame: CARD,
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            OPEN,
            Step::Click("mcp-own-0"),
            Step::WaitFor("mcp-tools"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "mcp-tool",
        hub: Some(chat_servers),
        frame: CARD,
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            OPEN,
            Step::Click("mcp-built-in-0"),
            Step::WaitFor("mcp-tools"),
            Step::Click("mcp-tool-3"),
            Step::WaitFor("mcp-about"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "mcp-servers-turn-ends",
        hub: Some(chat_servers_turn_ends),
        frame: TOOL_SERVERS,
        steps: &[Step::Select(FOCUS), Step::WaitFor("usage"), OPEN],
    },
    Screen {
        name: "mcp-servers-background",
        hub: Some(chat_servers_background),
        frame: TOOL_SERVERS,
        steps: &[Step::Select(FOCUS), Step::WaitFor("usage"), OPEN],
    },
    Screen {
        name: "mcp-servers-sign-in",
        hub: Some(chat_servers_to_sign_in_to),
        frame: TOOL_SERVERS,
        steps: &[Step::Select(FOCUS), Step::WaitFor("usage"), OPEN],
    },
    Screen {
        name: "mcp-servers-reload",
        hub: Some(chat_servers_to_sign_in_to),
        frame: TOOL_SERVERS,
        steps: &[Step::Select(FOCUS), Step::WaitFor("usage"), OPEN, Step::Point("mcp-hubs-1")],
    },
    Screen {
        name: "mcp-servers-starting-sign-in",
        hub: Some(starting_sign_in),
        frame: TOOL_SERVERS,
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            OPEN,
            Step::Click("mcp-sign-in-linear"),
            Step::WaitFor("mcp-end-sign-in"),
            Step::Point("mcp"),
        ],
    },
    Screen {
        name: "mcp-servers-signing-in",
        hub: Some(chat_servers_to_sign_in_to),
        frame: TOOL_SERVERS,
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            OPEN,
            Step::Click("mcp-sign-in-linear"),
            Step::WaitFor("mcp-reopen"),
            Step::Point("mcp"),
        ],
    },
    Screen {
        name: "mcp-servers-sign-in-refused",
        hub: Some(tool_sign_in_refused),
        frame: TOOL_SERVERS,
        steps: &[
            Step::Select(FOCUS),
            OPEN,
            Step::Click("mcp-sign-in-linear"),
            Step::WaitFor("mcp-why"),
            Step::Point("mcp"),
        ],
    },
    Screen {
        name: "mcp-servers-more-access",
        hub: Some(chat_servers_wanting_more_access),
        frame: TOOL_SERVERS,
        steps: &[Step::Select(FOCUS), Step::WaitFor("usage"), OPEN],
    },
    Screen {
        name: "mcp-servers-edited",
        hub: Some(chat_servers_edited),
        frame: TOOL_SERVERS,
        steps: &[Step::Select(FOCUS), Step::WaitFor("usage"), OPEN],
    },
    Screen {
        name: "context",
        hub: Some(context),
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
        hub: Some(context_capped),
        frame: CONTEXT,
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            Step::Hover { on: Target::Id("context"), shows: Region::ContextCard.id() },
        ],
    },
    Screen {
        name: "context-account",
        hub: Some(context_without_limits),
        // What the hover waits for is the bottom of the context card, so the frame names the whole card.
        frame: CONTEXT,
        steps: &[Step::Select(FOCUS), Step::Hover { on: Target::Id("context"), shows: "account" }],
    },
    Screen {
        name: "context-held-login",
        hub: Some(context_held_login),
        frame: CONTEXT,
        steps: &[Step::Select(FOCUS), Step::Hover { on: Target::Id("context"), shows: "account" }],
    },
    Screen {
        name: "usage",
        hub: Some(context),
        frame: Frame::Around(Part::Region(Region::Composer), &[Part::Region(Region::UsageCard)]),
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            Step::Hover { on: Target::Id("usage"), shows: Region::UsageCard.id() },
        ],
    },
    Screen {
        name: "usage-model-limit",
        hub: Some(context_with_a_models_limit),
        frame: Frame::Around(Part::Region(Region::Composer), &[Part::Region(Region::UsageCard)]),
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            Step::Hover { on: Target::Id("usage"), shows: Region::UsageCard.id() },
        ],
    },
    Screen {
        name: "usage-move",
        hub: Some(context_to_move),
        frame: Frame::Around(Part::Region(Region::Composer), &[Part::Region(Region::UsageCard)]),
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            Step::Hover { on: Target::Id("usage"), shows: Region::UsageCard.id() },
        ],
    },
    Screen {
        name: "usage-move-menu",
        hub: Some(context_to_move),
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
        hub: Some(context_placed_automatically),
        frame: Frame::Around(Part::Region(Region::Composer), &[Part::Region(Region::UsageCard)]),
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            Step::Hover { on: Target::Id("usage"), shows: Region::UsageCard.id() },
        ],
    },
    Screen {
        name: "push-and-reserve",
        hub: Some(super::workspace_screens::push_and_reserve),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::WindowWidth(gpui_kit::px(480.0)),
            Step::WaitFor("push-blocked"),
            Step::WaitFor("usage"),
        ],
    },
    Screen {
        name: "usage-in-reserve",
        hub: Some(context_in_reserve),
        frame: Frame::Around(Part::Region(Region::Composer), &[Part::Region(Region::UsageCard)]),
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            Step::Hover { on: Target::Id("usage"), shows: Region::UsageCard.id() },
        ],
    },
    Screen {
        name: "usage-in-reserve-menu",
        hub: Some(context_in_reserve),
        frame: Frame::Around(Part::Region(Region::Composer), &[Part::Region(Region::UsageCard), Part::Menu]),
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            Step::Hover { on: Target::Id("usage"), shows: Region::UsageCard.id() },
            Step::Click("account-move"),
        ],
    },
    Screen {
        name: "chat-needs-an-account",
        hub: Some(needs_an_account),
        frame: Frame::Around(Part::Region(Region::AccountWait), &[Part::Region(Region::Composer)]),
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "chat-needs-an-account-every-one-out",
        hub: Some(every_account_out),
        frame: Frame::Around(Part::Region(Region::AccountWait), &[Part::Region(Region::Composer)]),
        steps: &[Step::Select(FOCUS)],
    },
];
