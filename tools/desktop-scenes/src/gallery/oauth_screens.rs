use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::tool_server_screens::{ADD, AWAY, EDIT, PROJECT, SERVERS, dialog, mcp};
use super::worlds::{conversation, oauth_clients, rejected_credentials};

const FOCUSED: Step = Step::Select(FOCUS);
const OPEN: Step = Step::OpenSettings;
const LOADED: Step = Step::WaitFor("oauth-clients");
const CLIENTS: Step = Step::Click("oauth-clients");
const GOOGLE: Step = Step::Click("oauth-provider-0");
const OFFICE: Step = Step::Click("oauth-edit-1");

pub(crate) const SCREENS: &[Screen] = &[
    mcp("oauth-project", oauth_clients, &[FOCUSED, OPEN, PROJECT, SERVERS, LOADED]),
    mcp("oauth-cant-renew", rejected_credentials, &[FOCUSED, OPEN, PROJECT, SERVERS, LOADED]),
    dialog(
        "oauth-edit-gmail",
        oauth_clients,
        &[FOCUSED, OPEN, PROJECT, SERVERS, LOADED, Step::Click("mcp-more-gmail"), EDIT, AWAY],
    ),
    dialog(
        "oauth-directory",
        oauth_clients,
        &[FOCUSED, OPEN, PROJECT, SERVERS, LOADED, CLIENTS, Step::WaitFor("oauth-provider-0"), AWAY],
    ),
    dialog(
        "oauth-directory-hover",
        oauth_clients,
        &[
            FOCUSED,
            OPEN,
            PROJECT,
            SERVERS,
            LOADED,
            CLIENTS,
            Step::WaitFor("oauth-provider-1"),
            Step::Point("oauth-provider-1"),
        ],
    ),
    dialog(
        "oauth-replace",
        oauth_clients,
        &[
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
    dialog("mcp-catalog", conversation, &[FOCUSED, OPEN, PROJECT, SERVERS, ADD, AWAY]),
    dialog("mcp-catalog-search", conversation, &[FOCUSED, OPEN, PROJECT, SERVERS, ADD, Step::Type("drive"), AWAY]),
    dialog("mcp-catalog-empty", conversation, &[FOCUSED, OPEN, PROJECT, SERVERS, ADD, Step::Type("runbooks"), AWAY]),
    dialog("mcp-catalog-invalid", conversation, &[FOCUSED, OPEN, PROJECT, SERVERS, ADD, Step::Type("https://"), AWAY]),
    dialog(
        "mcp-catalog-second",
        oauth_clients,
        &[FOCUSED, OPEN, PROJECT, SERVERS, LOADED, ADD, Step::Click("Gmail"), AWAY],
    ),
    dialog(
        "mcp-catalog-connect",
        conversation,
        &[FOCUSED, OPEN, PROJECT, SERVERS, ADD, Step::Click("Google Drive"), AWAY],
    ),
    dialog(
        "mcp-catalog-custom",
        conversation,
        &[FOCUSED, OPEN, PROJECT, SERVERS, ADD, Step::Type("https://mcp.northwind.example/mcp"), AWAY],
    ),
    dialog(
        "mcp-catalog-exact",
        conversation,
        &[FOCUSED, OPEN, PROJECT, SERVERS, ADD, Step::Type("https://drivemcp.googleapis.com/mcp/v1"), AWAY],
    ),
    dialog(
        "oauth-add-drive",
        conversation,
        &[FOCUSED, OPEN, PROJECT, SERVERS, ADD, Step::Click("Google Drive"), Step::Click("catalog-edit"), AWAY],
    ),
    dialog(
        "oauth-add-gmail",
        conversation,
        &[FOCUSED, OPEN, PROJECT, SERVERS, ADD, Step::Click("Gmail"), Step::Click("catalog-edit"), AWAY],
    ),
    dialog(
        "oauth-add-calendar",
        conversation,
        &[FOCUSED, OPEN, PROJECT, SERVERS, ADD, Step::Click("Google Calendar"), Step::Click("catalog-edit"), AWAY],
    ),
    dialog(
        "oauth-add-slack",
        conversation,
        &[FOCUSED, OPEN, PROJECT, SERVERS, ADD, Step::Click("Slack"), Step::Click("catalog-edit"), AWAY],
    ),
    dialog(
        "oauth-add-notion",
        conversation,
        &[FOCUSED, OPEN, PROJECT, SERVERS, ADD, Step::Click("Notion"), Step::Click("catalog-edit"), AWAY],
    ),
];
