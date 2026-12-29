use std::rc::Rc;

use client_core::mcp_catalog::DRIVE;
use client_core::mcp_oauth::{Draft, Permissions as Choices, SERVERS_CHANGED, busy};
use gpui_kit::{AnyElement, App, Window};
use look::Dialog;
use look::on_boards::Undecided;
use protocol::client::mcp_oauth::{Review, Saved};
use protocol::client::tool_sign_ins::REDIRECT_PORTS;

use super::examples::input;
use crate::mcp_oauth::{Screen, View};
use crate::on_boards::mcp_catalog::connection;

#[derive(Clone, Copy)]
pub enum OAuthView {
    Settings(Example),
    Clients(Example),
    Empty(Example),
    Filled(Example),
    GoogleBranding,
    DriveSetup,
    Entered(Example),
    GmailReady,
    CalendarReady,
    Replace,
    Joined,
    Permissions(Permissions),
    Unverified,
    Busy,
}

#[derive(Clone, Copy)]
pub enum Example {
    Analysis,
    Drive,
    Gmail,
    Calendar,
    Existing,
    Notion,
    Slack,
}

#[derive(Clone, Copy)]
pub enum Permissions {
    Analysis,
    Drive,
    DriveAll,
    Calendar,
    Slack,
    SlackResults,
    Required,
    Custom,
}

pub(super) type Show = fn(Dialog, &Window, &App) -> AnyElement;

#[derive(Default)]
pub(super) struct Sample {
    pub draft: Option<Draft>,
    pub clients: Vec<Saved>,
    pub problem: Option<String>,
}

impl Sample {
    fn drive_setup(&mut self) -> Screen {
        let mut draft = Example::Drive.draft();
        draft.settings.selected.clone_from(&draft.settings.offered);
        self.draft = Some(draft);
        Screen::Settings
    }

    fn setup(&mut self, example: Example, view: OAuthView, window: &mut Window, cx: &mut App) -> Screen {
        let mut draft = example.draft();
        let initial = matches!(view, OAuthView::Settings(_) | OAuthView::Clients(_));
        if initial && !matches!(example, Example::Existing | Example::Notion | Example::Analysis) {
            draft.settings.selected.clear();
        }
        if matches!(view, OAuthView::Entered(_)) {
            draft.client = Some(example.entered());
        }
        self.draft = Some(draft);
        if matches!(view, OAuthView::Clients(_)) {
            Screen::Choose
        } else if matches!(view, OAuthView::Filled(_) | OAuthView::Empty(_)) {
            example.details(matches!(view, OAuthView::Filled(_)), window, cx)
        } else {
            Screen::Settings
        }
    }

    pub(super) fn dialog(&self, screen: &Screen, window: &Window, cx: &App) -> Dialog {
        let view = View {
            project: "roundhouse",
            clients: &self.clients,
            draft: self.draft.as_ref(),
            problem: self.problem.as_deref(),
            loading: false,
            saving: false,
            can_confirm: true,
            act: Rc::new(|_, _, _| {}),
            window,
            cx,
        };
        view.dialog(screen)
    }
}

pub fn mcp_oauth(view: OAuthView, show: Show) -> Undecided {
    Undecided::new(move |window, cx| {
        use OAuthView as V;
        let mut sample = Sample::default();
        let screen = match view {
            V::Settings(example)
            | V::Clients(example)
            | V::Entered(example)
            | V::Filled(example)
            | V::Empty(example) => sample.setup(example, view, window, cx),
            V::GoogleBranding => sample.setup(Example::Drive, V::Filled(Example::Drive), window, cx),
            V::DriveSetup => sample.drive_setup(),
            V::GmailReady | V::CalendarReady => {
                sample.draft =
                    Some(if matches!(view, V::GmailReady) { Example::Gmail } else { Example::Calendar }.draft());
                Screen::Settings
            }
            V::Replace | V::Joined => {
                let draft = Example::Existing.draft();
                let mut client = draft.settings.clients[0].clone();
                if matches!(view, V::Joined) {
                    client.servers.push("Calendar".into());
                    sample.problem = Some(SERVERS_CHANGED.into());
                }
                sample.draft = Some(draft);
                Screen::Replace { client, secret: input("replacement", "", true, window, cx) }
            }
            V::Permissions(which) => picker(which, &mut sample, window, cx),
            V::Unverified => {
                let target = Example::Drive.draft().target;
                let Err(why) = Draft::reviewed(target, Review::Unverified) else { unreachable!() };
                return show(connection(&DRIVE, Some(why), window, cx), window, cx);
            }
            V::Busy => {
                let mut draft = Example::Drive.draft();
                draft.client = Some(Example::Drive.entered());
                sample.draft = Some(draft);
                sample.problem = Some(busy(REDIRECT_PORTS[0]));
                Screen::Settings
            }
        };
        show(sample.dialog(&screen, window, cx), window, cx)
    })
}

fn picker(which: Permissions, sample: &mut Sample, window: &mut Window, cx: &mut App) -> Screen {
    let (example, query) = match which {
        Permissions::Analysis => (Example::Analysis, ""),
        Permissions::Drive | Permissions::DriveAll | Permissions::Required => (Example::Drive, ""),
        Permissions::Calendar => (Example::Calendar, "events"),
        Permissions::Slack | Permissions::SlackResults => (Example::Slack, "users:read"),
        Permissions::Custom => return Screen::Custom(input("tasks:read", "Scope name", false, window, cx)),
    };
    let mut draft = example.draft();
    if matches!(which, Permissions::Analysis) {
        draft.settings.selected.truncate(1);
    }
    if matches!(which, Permissions::Required) {
        draft.target.name = "Reports".into();
        draft.settings.offered = vec!["reports:read".into(), "reports:export".into()];
        draft.settings.required = vec!["reports:read".into()];
        draft.settings.selected.clone_from(&draft.settings.required);
    }
    let mut scopes = Choices::of(&draft.settings);
    if matches!(which, Permissions::DriveAll | Permissions::SlackResults) {
        scopes.set(&scopes.matches(query), true);
    }
    sample.draft = Some(draft);
    Screen::Permissions { scopes, search: input(query, "Search permissions or scopes", false, window, cx) }
}
