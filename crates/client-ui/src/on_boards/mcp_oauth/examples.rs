use client_core::mcp_oauth::Draft;
use gpui_kit::component::input::InputState;
use gpui_kit::{App, AppContext as _, Entity, Window};
use protocol::client::mcp_oauth::{ClientSecret, Registration, Saved, Selection, Settings, Setup, Target};

use super::view::Example;
use crate::mcp_oauth::Screen;

pub(super) const GOOGLE: &str = "https://accounts.google.com";
pub(super) const SLACK: &str = "https://mcp.slack.com";
pub(super) const OFFICE: &str = "472918630521-6d4m2r9n1q5c8k3s7v0b4j2f9h6p1ta8.apps.googleusercontent.com";
pub(super) const PLANNING: &str = "472918630521-89pq2ha38n5k7w3t2m9f9hc1jj2d67ke.apps.googleusercontent.com";

pub(super) fn client(issuer: &str, name: &str, id: &str, servers: &[&str]) -> Saved {
    Saved {
        registration: Registration { issuer: issuer.into(), client_id: id.into() },
        name: name.into(),
        has_secret: issuer == GOOGLE,
        servers: servers.iter().map(|id| (*id).into()).collect(),
        revision: protocol::model::Rev::default(),
    }
}

pub(super) fn input(
    value: &str,
    placeholder: &'static str,
    masked: bool,
    window: &mut Window,
    cx: &mut App,
) -> Entity<InputState> {
    cx.new(|cx| InputState::new(window, cx).masked(masked).placeholder(placeholder).default_value(value.to_owned()))
}

impl Example {
    pub(super) fn details(self, filled: bool, window: &mut Window, cx: &mut App) -> Screen {
        let (name, id, secret) = self.values();
        let fill = |s| if filled { s } else { "" };
        Screen::Details {
            name: input(fill(name), "Name in this project", false, window, cx),
            id: input(fill(id), "", false, window, cx),
            secret: input(fill(secret), "Only if the service requires a secret", true, window, cx),
        }
    }

    fn values(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Drive => ("Office", OFFICE, "example-secret"),
            Self::Existing | Self::Gmail => ("Mail", "1047-mail.apps.googleusercontent.com", "example-secret"),
            Self::Calendar => ("Planning", PLANNING, "example-secret"),
            Self::Slack => ("Internal", "123456789.987654321", ""),
            Self::Notion => ("Notes", "notes-desktop", ""),
            Self::Analysis => ("Benchmarks", "benchmarks-desktop", ""),
        }
    }

    pub(super) fn entered(self) -> Selection {
        let (name, id, secret) = self.values();
        Selection::New {
            name: name.into(),
            client_id: id.into(),
            secret: (!secret.is_empty()).then(|| ClientSecret::new(secret)),
        }
    }

    pub(super) fn draft(self) -> Draft {
        let (name, host, issuer, offered, selected) = match self {
            Self::Drive => ("Drive", "drivemcp.googleapis.com/mcp/v1", GOOGLE, DRIVE_SCOPES, &DRIVE_SCOPES[..1]),
            Self::Gmail | Self::Existing => {
                ("Gmail", "gmailmcp.googleapis.com/mcp/v1", GOOGLE, MAIL_SCOPES, &MAIL_SCOPES[..1])
            }
            Self::Calendar => ("Calendar", "calendarmcp.googleapis.com/mcp/v1", GOOGLE, EVENTS, &EVENTS[..1]),
            Self::Slack => (
                "Slack",
                "mcp.slack.com/mcp",
                SLACK,
                SLACK_SCOPES,
                &["channels:read", "channels:history", "users:read"][..],
            ),
            Self::Notion => {
                ("Notion", "mcp.notion.com/mcp", "https://mcp.notion.com", &["default"][..], &["default"][..])
            }
            Self::Analysis => (
                "Artificial Analysis",
                "mcp.artificialanalysis.ai/mcp",
                "https://artificialanalysis.ai",
                ANALYSIS_SCOPES,
                ANALYSIS_SCOPES,
            ),
        };
        let editing = matches!(self, Self::Existing);
        let mut settings = Settings {
            issuer: issuer.into(),
            setup: if matches!(self, Self::Notion | Self::Analysis) {
                Setup::ClientDocument
            } else {
                Setup::Registered
            },
            clients: Vec::new(),
            offered: offered.iter().map(|s| (*s).into()).collect(),
            selected: selected.iter().map(|s| (*s).into()).collect(),
            current: editing.then(|| OFFICE.to_owned()),
            required: Vec::new(),
        };
        let client = match self {
            Self::Gmail | Self::Calendar | Self::Existing => {
                let servers: &[&str] = if matches!(self, Self::Gmail) { &["Drive"] } else { &["Drive", "Gmail"] };
                let app = client(GOOGLE, "Office", OFFICE, servers);
                let selected = client_core::mcp_oauth::saved(&app);
                settings.clients.push(app);
                Some(selected)
            }
            Self::Notion | Self::Analysis => Some(Selection::Automatic),
            Self::Drive | Self::Slack => None,
        };
        let target = Target {
            project: "roundhouse".into(),
            server: name.into(),
            name: name.into(),
            url: format!("https://{host}"),
            existing: editing.then(protocol::model::Rev::default),
        };
        Draft { target, settings, client, allows_defaults: false }
    }
}

const ANALYSIS_SCOPES: &[&str] = &["language:read", "media:read", "hardware:read", "offline_access"];
const DRIVE_SCOPES: &[&str] = &[
    "https://www.googleapis.com/auth/drive.readonly",
    "https://www.googleapis.com/auth/drive.file",
    "https://www.googleapis.com/auth/drive",
];
const MAIL_SCOPES: &[&str] = &[
    "https://www.googleapis.com/auth/gmail.readonly",
    "https://mail.google.com/",
    "https://www.googleapis.com/auth/gmail.compose",
    "https://www.googleapis.com/auth/gmail.drafts",
    "https://www.googleapis.com/auth/gmail.drafts.create",
    "https://www.googleapis.com/auth/gmail.drafts.readonly",
    "https://www.googleapis.com/auth/gmail.labels",
    "https://www.googleapis.com/auth/gmail.labels.create",
    "https://www.googleapis.com/auth/gmail.labels.readonly",
    "https://www.googleapis.com/auth/gmail.messages",
    "https://www.googleapis.com/auth/gmail.messages.delete",
    "https://www.googleapis.com/auth/gmail.messages.modify",
    "https://www.googleapis.com/auth/gmail.messages.readonly",
    "https://www.googleapis.com/auth/gmail.metadata",
    "https://www.googleapis.com/auth/gmail.modify",
    "https://www.googleapis.com/auth/gmail.send",
    "https://www.googleapis.com/auth/gmail.send.self",
    "https://www.googleapis.com/auth/gmail.settings.basic",
    "https://www.googleapis.com/auth/gmail.settings.filters",
    "https://www.googleapis.com/auth/gmail.settings.filters.readonly",
];
const EVENTS: &[&str] = &[
    "https://www.googleapis.com/auth/calendar.events.readonly",
    "https://www.googleapis.com/auth/calendar",
    "https://www.googleapis.com/auth/calendar.acls",
    "https://www.googleapis.com/auth/calendar.calendarlist",
    "https://www.googleapis.com/auth/calendar.calendarlist.readonly",
    "https://www.googleapis.com/auth/calendar.calendars",
    "https://www.googleapis.com/auth/calendar.calendars.readonly",
    "https://www.googleapis.com/auth/calendar.events",
    "https://www.googleapis.com/auth/calendar.events.freebusy",
    "https://www.googleapis.com/auth/calendar.freebusy",
    "https://www.googleapis.com/auth/calendar.readonly",
    "https://www.googleapis.com/auth/calendar.settings.readonly",
];
const SLACK_SCOPES: &[&str] = &[
    "canvases:read",
    "canvases:write",
    "channels:history",
    "channels:read",
    "channels:write",
    "chat:write",
    "emoji:read",
    "files:read",
    "files:write",
    "groups:history",
    "groups:read",
    "groups:write",
    "im:history",
    "im:read",
    "im:write",
    "lists:read",
    "lists:write",
    "mpim:history",
    "mpim:read",
    "mpim:write",
    "pins:read",
    "pins:write",
    "reactions:read",
    "reactions:write",
    "search:read.files",
    "search:read.im",
    "search:read.mpim",
    "search:read.private",
    "search:read.public",
    "search:read.users",
    "todos:read",
    "todos:write",
    "users:read",
    "users:read.email",
];
