use std::rc::Rc;

use client_core::mcp_oauth::{Draft, Permissions as Choices, REJECTED_CLIENT, SERVERS_CHANGED, busy};
use gpui_kit::{AnyElement, App, IntoElement as _, ParentElement as _, Window};
use look::Dialog;
use look::on_boards::Undecided;
use protocol::client::mcp_oauth::{Review, Saved};
use protocol::client::tool_sign_ins::REDIRECT_PORTS;

use super::examples::input;
use super::refusal::Refusal;
use crate::mcp_oauth::{Screen, View, problem};

#[derive(Clone, Copy)]
pub enum OAuthView {
    Settings(Example),
    Clients(Example),
    Empty(Example),
    Filled(Example),
    GoogleBranding,
    DriveSetup,
    RefusedSignIn(Refusal),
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
    fn drive_setup(&mut self, entered: bool) -> Screen {
        let mut draft = Example::Drive.draft();
        draft.settings.selected.clone_from(&draft.settings.offered);
        if entered {
            draft.client = Some(Example::Drive.entered());
        }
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
            V::GoogleBranding => return google_branding(show, window, cx),
            V::DriveSetup => sample.drive_setup(false),
            V::RefusedSignIn(refusal) => {
                let screen = sample.drive_setup(true);
                let dialog = sample.dialog(&screen, window, cx).child(refusal.message(window, cx));
                return show(dialog, window, cx);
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
        show(sample.dialog(&screen, window, cx), window, cx)
    })
}

fn google_branding(show: Show, window: &mut Window, cx: &mut App) -> AnyElement {
    let sample = Sample { draft: Some(Example::Drive.draft()), ..Sample::default() };
    let screen = Example::Drive.details(true, window, cx);
    let dialog = sample.dialog(&screen, window, cx).lead(
        "If Google asks for a redirect URI, copy it below. Client name is local to this project. Google shows the \
         app name from Google Auth Platform → Branding.",
    );
    show(dialog, window, cx)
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
