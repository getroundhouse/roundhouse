#![cfg(test)]

use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::tool_server_screens::{ADD, AWAY, EDIT, PROJECT, SERVERS, URL, dialog, mcp};
use super::worlds::{conversation, oauth_clients, rejected_credentials};

const SEVEN: Step = Step::ClientSeven;
const FOCUSED: Step = Step::Select(FOCUS);
const OPEN: Step = Step::OpenSettings;
const LOADED: Step = Step::WaitFor("oauth-clients");
const CLIENTS: Step = Step::Click("oauth-clients");
const GOOGLE: Step = Step::Click("oauth-provider-0");
const OFFICE: Step = Step::Click("oauth-edit-1");

pub(crate) const SCREENS: &[Screen] = &[
    mcp("oauth-project", oauth_clients, &[SEVEN, FOCUSED, OPEN, PROJECT, SERVERS, LOADED]),
    mcp("oauth-cant-renew", rejected_credentials, &[SEVEN, FOCUSED, OPEN, PROJECT, SERVERS, LOADED]),
    dialog(
        "oauth-edit-gmail",
        oauth_clients,
        &[SEVEN, FOCUSED, OPEN, PROJECT, SERVERS, LOADED, Step::Click("mcp-more-gmail"), EDIT, AWAY],
    ),
    dialog(
        "oauth-directory",
        oauth_clients,
        &[SEVEN, FOCUSED, OPEN, PROJECT, SERVERS, LOADED, CLIENTS, Step::WaitFor("oauth-provider-0"), AWAY],
    ),
    dialog(
        "oauth-replace",
        oauth_clients,
        &[
            SEVEN,
            FOCUSED,
            OPEN,
            PROJECT,
            SERVERS,
            LOADED,
            CLIENTS,
            Step::WaitFor("oauth-provider-0"),
            GOOGLE,
            OFFICE,
            Step::Click("oauth-replace"),
            AWAY,
        ],
    ),
    dialog(
        "oauth-add-drive",
        conversation,
        &[
            SEVEN,
            FOCUSED,
            OPEN,
            PROJECT,
            SERVERS,
            ADD,
            Step::Type("Drive"),
            URL,
            Step::Type("https://drivemcp.googleapis.com/mcp/v1"),
            AWAY,
        ],
    ),
    dialog(
        "oauth-add-gmail",
        conversation,
        &[
            SEVEN,
            FOCUSED,
            OPEN,
            PROJECT,
            SERVERS,
            ADD,
            Step::Type("Gmail"),
            URL,
            Step::Type("https://gmailmcp.googleapis.com/mcp/v1"),
            AWAY,
        ],
    ),
    dialog(
        "oauth-add-calendar",
        conversation,
        &[
            SEVEN,
            FOCUSED,
            OPEN,
            PROJECT,
            SERVERS,
            ADD,
            Step::Type("Calendar"),
            URL,
            Step::Type("https://calendarmcp.googleapis.com/mcp/v1"),
            AWAY,
        ],
    ),
    dialog(
        "oauth-add-slack",
        conversation,
        &[
            SEVEN,
            FOCUSED,
            OPEN,
            PROJECT,
            SERVERS,
            ADD,
            Step::Type("Slack"),
            URL,
            Step::Type("https://mcp.slack.com/mcp"),
            AWAY,
        ],
    ),
    dialog(
        "oauth-add-notion",
        conversation,
        &[
            SEVEN,
            FOCUSED,
            OPEN,
            PROJECT,
            SERVERS,
            ADD,
            Step::Type("Notion"),
            URL,
            Step::Type("https://mcp.notion.com/mcp"),
            AWAY,
        ],
    ),
];
