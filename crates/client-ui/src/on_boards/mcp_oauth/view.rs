use std::rc::Rc;

use client_core::mcp_oauth::{Draft, Permissions as Choices, REJECTED_CLIENT, SERVERS_CHANGED, busy};
use gpui_kit::{AnyElement, App, IntoElement as _, Window};
use look::Dialog;
use look::on_boards::Undecided;
use protocol::client::mcp_oauth::{Review, Saved};
use protocol::client::tool_sign_ins::REDIRECT_PORTS;

use super::examples::input;
use crate::mcp_oauth::{Screen, View, problem};

#[derive(Clone, Copy)]
pub enum OAuthView {
    Settings(Example),
    Clients(Example),
    Empty(Example),
    Filled(Example),
    Entered(Example),
    GmailReady,
    CalendarReady,
    Replace,
    Joined,
    Permissions(Permissions),
    Unverified,
    Busy,
    Refused,
}

#[derive(Clone, Copy)]
pub enum Example {
    Drive,
    Gmail,
    Calendar,
    Existing,
    Notion,
    Slack,
}

#[derive(Clone, Copy)]
pub enum Permissions {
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
    pub(super) fn show(&self, screen: &Screen, show: Show, window: &Window, cx: &App) -> AnyElement {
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
        show(view.dialog(screen), window, cx)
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
            | V::Empty(example) => {
                let mut draft = example.draft();
                if matches!(view, V::Settings(_) | V::Clients(_))
                    && !matches!(example, Example::Existing | Example::Notion)
                {
                    draft.settings.selected.clear();
                }
                if matches!(view, V::Entered(_)) {
                    draft.client = Some(example.entered());
                }
                sample.draft = Some(draft);
                if matches!(view, V::Clients(_)) {
                    Screen::Choose
                } else if matches!(view, V::Filled(_) | V::Empty(_)) {
                    example.details(matches!(view, V::Filled(_)), window, cx)
                } else {
                    Screen::Settings
                }
            }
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
                return problem("mcp-refused", why).into_any_element();
            }
            V::Busy | V::Refused => {
                let mut draft = Example::Drive.draft();
                draft.client = Some(Example::Drive.entered());
                sample.draft = Some(draft);
                sample.problem =
                    Some(if matches!(view, V::Busy) { busy(REDIRECT_PORTS[0]) } else { REJECTED_CLIENT.into() });
                Screen::Settings
            }
        };
        sample.show(&screen, show, window, cx)
    })
}

fn picker(which: Permissions, sample: &mut Sample, window: &mut Window, cx: &mut App) -> Screen {
    let (example, query) = match which {
        Permissions::Drive | Permissions::DriveAll | Permissions::Required => (Example::Drive, ""),
        Permissions::Calendar => (Example::Calendar, "events"),
        Permissions::Slack | Permissions::SlackResults => (Example::Slack, "users:read"),
        Permissions::Custom => return Screen::Custom(input("tasks:read", "Scope name", false, window, cx)),
    };
    let mut draft = example.draft();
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
