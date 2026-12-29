use gpui_kit::px;
use test_hub::TestHub;

use super::frame::Frame;
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::{
    chat_servers_wanting_more_access, conversation, no_tool_sign_in, older_tool_servers, one_tool_server,
    open_tool_server, tool_server_asked, tool_server_key_refused, tool_server_refused, tool_server_unreached,
    tool_servers, tool_servers_to_edit, tool_sign_in_refused, tool_sign_in_waiting,
};

pub(super) const SERVERS: Step = Step::Click("settings-page-mcp");
pub(super) const ADD: Step = Step::Click("mcp-add");
pub(super) const URL: Step = Step::Click("mcp-url");
pub(super) const PROJECT: Step = Step::Click("settings-page-project-repo-1");
const METRICS: Step = Step::Click("mcp-more-metrics");
const RUNBOOKS: Step = Step::Click("mcp-more-runbooks");
pub(super) const EDIT: Step = Step::ClickItem("Edit…");
const ALL: Step = Step::Press("secondary-a");
const GO: Step = Step::Click("mcp-panel-go");
const SIX: Step = Step::ClientSix;
const SEL: Step = Step::Select(FOCUS);
const OPEN: Step = Step::OpenSettings;

/// Move the pointer off the form.
pub(super) const AWAY: Step = Step::Point("settings-page-mcp");

pub(super) const fn mcp(name: &'static str, hub: fn() -> TestHub, steps: &'static [Step]) -> Screen {
    Screen { name, hub: Some(hub), frame: Frame::Layout, steps }
}

pub(super) const fn dialog(name: &'static str, hub: fn() -> TestHub, steps: &'static [Step]) -> Screen {
    Screen { name, hub: Some(hub), frame: Frame::Dialog, steps }
}

pub(crate) const SCREENS: &[Screen] = &[
    mcp("settings-mcp-wide", tool_servers, &[SEL, OPEN, PROJECT, SERVERS, Step::WindowWidth(px(1650.0))]),
    mcp("settings-mcp-one-sidebar", tool_servers, &[SEL, OPEN, PROJECT, SERVERS, Step::WindowWidth(px(800.0))]),
    mcp(
        "settings-mcp-smallest",
        chat_servers_wanting_more_access,
        &[SEL, OPEN, PROJECT, SERVERS, Step::WindowWidth(px(480.0))],
    ),
    mcp(
        "settings-project-smallest",
        tool_servers,
        &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROJECT,
            SERVERS,
            Step::WindowWidth(px(480.0)),
            Step::Click("settings-back"),
        ],
    ),
    mcp("settings-mcp", tool_servers, &[Step::Select(FOCUS), Step::OpenSettings, PROJECT, SERVERS]),
    mcp("settings-mcp-more-access", chat_servers_wanting_more_access, &[SEL, OPEN, PROJECT, SERVERS]),
    mcp(
        "settings-mcp-other",
        tool_servers,
        &[Step::Select(FOCUS), Step::OpenSettings, Step::Click("settings-page-project-repo-2"), SERVERS],
    ),
    mcp("settings-mcp-older", older_tool_servers, &[Step::Select(FOCUS), Step::OpenSettings, PROJECT, SERVERS]),
    mcp("settings-mcp-narrow", tool_servers, &[SEL, Step::WindowWidth(px(1010.0)), OPEN, PROJECT, SERVERS]),
    dialog(
        "settings-mcp-add-smallest",
        tool_servers,
        &[SEL, OPEN, PROJECT, SERVERS, Step::WindowWidth(px(480.0)), ADD],
    ),
    dialog(
        "settings-mcp-remove",
        tool_servers,
        &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROJECT,
            SERVERS,
            Step::Click("mcp-more-linear"),
            Step::ClickItem("Remove…"),
            AWAY,
        ],
    ),
    mcp("settings-mcp-none", conversation, &[Step::Select(FOCUS), Step::OpenSettings, PROJECT, SERVERS]),
    dialog(
        "settings-mcp-authentication",
        one_tool_server,
        &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROJECT,
            SERVERS,
            ADD,
            Step::Type("https://mcp.notion.example/mcp"),
            Step::Click("mcp-name"),
            Step::Type("Notion"),
            Step::Click("mcp-way-none"),
            AWAY,
        ],
    ),
    dialog(
        "settings-mcp-key",
        one_tool_server,
        &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROJECT,
            SERVERS,
            ADD,
            Step::Type("https://mcp.northwind.example/mcp"),
            Step::Click("mcp-name"),
            Step::Type("Runbooks"),
            Step::Click("mcp-way-key"),
            Step::Type("a-made-up-key"),
            AWAY,
        ],
    ),
    dialog(
        "settings-mcp-second",
        one_tool_server,
        &[
            SIX,
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROJECT,
            SERVERS,
            ADD,
            Step::Click("Linear"),
            Step::Click("mcp-name"),
            ALL,
            Step::Type("Linear (Northwind)"),
            AWAY,
        ],
    ),
    dialog(
        "settings-mcp-sign-in",
        one_tool_server,
        &[
            SIX,
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROJECT,
            SERVERS,
            ADD,
            Step::Type("https://mcp.notion.example/mcp"),
            Step::Click("mcp-name"),
            Step::Type("Notion"),
            AWAY,
        ],
    ),
    mcp(
        "settings-mcp-waiting",
        tool_sign_in_waiting,
        &[
            Step::ClientSix,
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROJECT,
            SERVERS,
            ADD,
            Step::Type("https://mcp.notion.example/mcp"),
            Step::Click("mcp-name"),
            Step::Type("Notion"),
            GO,
            Step::WaitFor("mcp-open-page"),
            AWAY,
        ],
    ),
    dialog(
        "settings-mcp-open-server",
        open_tool_server,
        &[
            Step::ClientSix,
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROJECT,
            SERVERS,
            ADD,
            Step::Type("https://docs.northwind.example/mcp"),
            Step::Click("mcp-name"),
            Step::Type("Docs"),
            GO,
            Step::WaitFor("mcp-refused"),
            AWAY,
        ],
    ),
    dialog(
        "settings-mcp-cant-sign-in",
        no_tool_sign_in,
        &[
            Step::ClientSix,
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROJECT,
            SERVERS,
            ADD,
            Step::Type("https://mcp.northwind.example/mcp"),
            Step::Click("mcp-name"),
            Step::Type("Runbooks"),
            GO,
            Step::WaitFor("mcp-refused"),
            AWAY,
        ],
    ),
    dialog(
        "settings-mcp-sign-in-refused",
        tool_sign_in_refused,
        &[
            Step::ClientSix,
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROJECT,
            SERVERS,
            ADD,
            Step::Click("Linear"),
            Step::Click("mcp-name"),
            ALL,
            Step::Type("Linear (Ada)"),
            GO,
            Step::WaitFor("mcp-refused"),
            AWAY,
        ],
    ),
    mcp(
        "settings-mcp-again-refused",
        tool_sign_in_refused,
        &[
            Step::ClientSix,
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROJECT,
            SERVERS,
            Step::Click("mcp-more-linear"),
            Step::ClickItem("Sign in again"),
            Step::WaitFor("mcp-sign-in-details"),
            Step::Click("mcp-sign-in-details"),
            Step::WaitFor("mcp-sign-in-reason"),
            AWAY,
        ],
    ),
    dialog(
        "settings-mcp-refused",
        tool_server_refused,
        &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROJECT,
            SERVERS,
            ADD,
            Step::Type("https://docs.northwind.example/mcp"),
            Step::Click("mcp-name"),
            Step::Type("Linear"),
            Step::Click("mcp-way-none"),
            Step::WaitFor("mcp-conflict"),
            AWAY,
        ],
    ),
    dialog(
        "settings-mcp-asking",
        tool_server_asked,
        &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROJECT,
            SERVERS,
            ADD,
            Step::Type("https://docs.northwind.example/mcp"),
            Step::Click("mcp-name"),
            Step::Type("Docs"),
            Step::Click("mcp-way-none"),
            GO,
            Step::WaitFor("mcp-asking"),
            AWAY,
        ],
    ),
    dialog(
        "settings-mcp-key-refused",
        tool_server_key_refused,
        &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROJECT,
            SERVERS,
            ADD,
            Step::Type("https://mcp.northwind.example/mcp"),
            Step::Click("mcp-name"),
            Step::Type("Runbooks"),
            Step::Click("mcp-way-key"),
            Step::Type("a-made-up-key"),
            GO,
            Step::WaitFor("mcp-refused"),
            AWAY,
        ],
    ),
    dialog(
        "settings-mcp-edit-unreached",
        tool_server_unreached,
        &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROJECT,
            SERVERS,
            RUNBOOKS,
            EDIT,
            URL,
            ALL,
            Step::Type("https://mcp.contoso.example/mcp"),
            Step::Click("mcp-key"),
            Step::Type("a-made-up-key"),
            GO,
            Step::WaitFor("mcp-refused"),
            AWAY,
        ],
    ),
    mcp(
        "settings-mcp-menu",
        tool_servers,
        &[Step::Select(FOCUS), Step::OpenSettings, PROJECT, SERVERS, Step::Click("mcp-more-linear")],
    ),
    dialog(
        "settings-mcp-edit-query",
        tool_servers_to_edit,
        &[
            SIX,
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROJECT,
            SERVERS,
            METRICS,
            EDIT,
            URL,
            ALL,
            Step::Type("https://mcp.metrics.example/v1/mcp?toolsets=core,apm"),
            AWAY,
        ],
    ),
    dialog(
        "settings-mcp-edit-moved",
        tool_servers_to_edit,
        &[
            SIX,
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROJECT,
            SERVERS,
            METRICS,
            EDIT,
            URL,
            ALL,
            Step::Type("https://mcp.eu.metrics.example/v1/mcp?toolsets=core"),
            AWAY,
        ],
    ),
    dialog(
        "settings-mcp-edit-key",
        tool_servers_to_edit,
        &[Step::Select(FOCUS), Step::OpenSettings, PROJECT, SERVERS, RUNBOOKS, EDIT, Step::Click("mcp-key"), AWAY],
    ),
    dialog(
        "settings-mcp-edit-key-moved",
        tool_servers_to_edit,
        &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROJECT,
            SERVERS,
            RUNBOOKS,
            EDIT,
            URL,
            ALL,
            Step::Type("https://mcp.contoso.example/mcp"),
            AWAY,
        ],
    ),
    dialog(
        "settings-mcp-key-in-url",
        one_tool_server,
        &[
            SIX,
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROJECT,
            SERVERS,
            ADD,
            Step::Type("https://mcp.search.example/mcp?searchApiKey=made-up-0123456789"),
            Step::Click("mcp-name"),
            Step::Type("Search"),
            AWAY,
        ],
    ),
];
