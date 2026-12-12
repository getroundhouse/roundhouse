#![cfg(test)]

use test_hub::TestHub;

use super::frame::Frame;
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::{
    chat_servers_wanting_more_access, conversation, no_tool_sign_in, one_tool_server, open_tool_server,
    tool_server_asked, tool_server_key_refused, tool_server_refused, tool_server_unreached, tool_servers,
    tool_servers_to_edit, tool_sign_in_refused, tool_sign_in_waiting,
};

const SERVERS: Step = Step::Click("settings-page-mcp");
const ADD: Step = Step::Click("mcp-add");
const URL: Step = Step::Click("mcp-url");
const WAYS: Step = Step::Click("mcp-way");
const METRICS: Step = Step::Click("mcp-more-metrics");
const RUNBOOKS: Step = Step::Click("mcp-more-runbooks");
const EDIT: Step = Step::ClickItem("Edit");
const ALL: Step = Step::Press("secondary-a");
const GO: Step = Step::Click("mcp-panel-go");

/// What the panel says under its title has no hover effect.
const AWAY: Step = Step::Point("mcp-panel-says");

const fn mcp(name: &'static str, hub: fn() -> TestHub, steps: &'static [Step]) -> Screen {
    Screen { name, hub: Some(hub), frame: Frame::Layout, steps }
}

pub(crate) const SCREENS: &[Screen] = &[
    mcp("settings-mcp", tool_servers, &[Step::Select(FOCUS), Step::OpenSettings, SERVERS]),
    mcp(
        "settings-project",
        tool_servers,
        &[Step::Select(FOCUS), Step::OpenSettings, Step::Click("settings-page-project")],
    ),
    mcp(
        "settings-project-one",
        tool_servers,
        &[Step::Select(FOCUS), Step::OpenSettings, Step::Click("settings-page-other-project")],
    ),
    mcp(
        "settings-mcp-more-access",
        chat_servers_wanting_more_access,
        &[Step::Select(FOCUS), Step::OpenSettings, SERVERS],
    ),
    mcp("settings-mcp-none", conversation, &[Step::Select(FOCUS), Step::OpenSettings, SERVERS]),
    mcp(
        "settings-mcp-authentication",
        one_tool_server,
        &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            SERVERS,
            ADD,
            Step::Type("Notion"),
            URL,
            Step::Type("https://mcp.notion.example/mcp"),
            WAYS,
        ],
    ),
    mcp(
        "settings-mcp-key",
        one_tool_server,
        &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            SERVERS,
            ADD,
            Step::Type("Runbooks"),
            URL,
            Step::Type("https://mcp.northwind.example/mcp"),
            WAYS,
            Step::ClickItem("Key, Sent with every request"),
            Step::Type("a-made-up-key"),
            AWAY,
        ],
    ),
    mcp(
        "settings-mcp-second",
        one_tool_server,
        &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            SERVERS,
            ADD,
            Step::Type("Linear (Northwind)"),
            URL,
            Step::Type("https://mcp.linear.app/mcp"),
            AWAY,
        ],
    ),
    mcp(
        "settings-mcp-sign-in",
        one_tool_server,
        &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            SERVERS,
            ADD,
            Step::Type("Notion"),
            URL,
            Step::Type("https://mcp.notion.example/mcp"),
            AWAY,
        ],
    ),
    mcp(
        "settings-mcp-waiting",
        tool_sign_in_waiting,
        &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            SERVERS,
            ADD,
            Step::Type("Notion"),
            URL,
            Step::Type("https://mcp.notion.example/mcp"),
            GO,
            Step::WaitFor("mcp-open-page"),
            AWAY,
        ],
    ),
    mcp(
        "settings-mcp-open-server",
        open_tool_server,
        &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            SERVERS,
            ADD,
            Step::Type("Docs"),
            URL,
            Step::Type("https://docs.northwind.example/mcp"),
            GO,
            Step::WaitFor("mcp-refused"),
            AWAY,
        ],
    ),
    mcp(
        "settings-mcp-cant-sign-in",
        no_tool_sign_in,
        &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            SERVERS,
            ADD,
            Step::Type("Runbooks"),
            URL,
            Step::Type("https://mcp.northwind.example/mcp"),
            GO,
            Step::WaitFor("mcp-refused"),
            AWAY,
        ],
    ),
    mcp(
        "settings-mcp-sign-in-refused",
        tool_sign_in_refused,
        &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            SERVERS,
            ADD,
            Step::Type("Linear (Ada)"),
            URL,
            Step::Type("https://mcp.linear.app/mcp"),
            GO,
            Step::WaitFor("mcp-refused"),
            AWAY,
        ],
    ),
    mcp(
        "settings-mcp-again-refused",
        tool_sign_in_refused,
        &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            SERVERS,
            Step::Click("mcp-more-linear"),
            Step::ClickItem("Sign in again"),
            Step::WaitFor("mcp-refused"),
            AWAY,
        ],
    ),
    mcp(
        "settings-mcp-refused",
        tool_server_refused,
        &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            SERVERS,
            ADD,
            Step::Type("Linear"),
            URL,
            Step::Type("https://docs.northwind.example/mcp"),
            WAYS,
            Step::ClickItem("None, Anyone can use it"),
            GO,
            Step::WaitFor("mcp-refused"),
            AWAY,
        ],
    ),
    mcp(
        "settings-mcp-asking",
        tool_server_asked,
        &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            SERVERS,
            ADD,
            Step::Type("Docs"),
            URL,
            Step::Type("https://docs.northwind.example/mcp"),
            WAYS,
            Step::ClickItem("None, Anyone can use it"),
            GO,
            Step::WaitFor("mcp-asking"),
            AWAY,
        ],
    ),
    mcp(
        "settings-mcp-key-refused",
        tool_server_key_refused,
        &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            SERVERS,
            ADD,
            Step::Type("Runbooks"),
            URL,
            Step::Type("https://mcp.northwind.example/mcp"),
            WAYS,
            Step::ClickItem("Key, Sent with every request"),
            Step::Type("a-made-up-key"),
            GO,
            Step::WaitFor("mcp-refused"),
            AWAY,
        ],
    ),
    mcp(
        "settings-mcp-edit-unreached",
        tool_server_unreached,
        &[
            Step::Select(FOCUS),
            Step::OpenSettings,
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
        &[Step::Select(FOCUS), Step::OpenSettings, SERVERS, Step::Click("mcp-more-linear")],
    ),
    mcp(
        "settings-mcp-edit-query",
        tool_servers_to_edit,
        &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            SERVERS,
            METRICS,
            EDIT,
            URL,
            ALL,
            Step::Type("https://mcp.metrics.example/v1/mcp?toolsets=core,apm"),
            AWAY,
        ],
    ),
    mcp(
        "settings-mcp-edit-moved",
        tool_servers_to_edit,
        &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            SERVERS,
            METRICS,
            EDIT,
            URL,
            ALL,
            Step::Type("https://mcp.eu.metrics.example/v1/mcp?toolsets=core"),
            AWAY,
        ],
    ),
    mcp(
        "settings-mcp-edit-key",
        tool_servers_to_edit,
        &[Step::Select(FOCUS), Step::OpenSettings, SERVERS, RUNBOOKS, EDIT, Step::Click("mcp-key"), AWAY],
    ),
    mcp(
        "settings-mcp-edit-key-moved",
        tool_servers_to_edit,
        &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            SERVERS,
            RUNBOOKS,
            EDIT,
            URL,
            ALL,
            Step::Type("https://mcp.contoso.example/mcp"),
            AWAY,
        ],
    ),
    mcp(
        "settings-mcp-key-in-url",
        one_tool_server,
        &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            SERVERS,
            ADD,
            Step::Type("Search"),
            URL,
            Step::Type("https://mcp.search.example/mcp?searchApiKey=made-up-0123456789"),
            AWAY,
        ],
    ),
];
