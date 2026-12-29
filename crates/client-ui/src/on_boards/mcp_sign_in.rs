use std::sync::Arc;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{AnyView, App, IntoElement as _, ParentElement as _, Styled as _, Window, px};
use look::on_boards::Undecided;
use look::{ControlSize, Lined as _, Menu, Type, Typeset as _};
use protocol::model::ToolServerUrl;

use crate::ToolServerIcon;
use crate::collections::account_row::{self, Columns, Detail, Picture, Row, Tone};
use crate::mcp_sign_in::{self, Action, Setup};

#[derive(Clone, Copy)]
pub enum McpSignIn {
    Starting,
    Waiting,
    Finishing,
    Editing,
    Expired,
    ExpiredDraft,
    Rejected,
    Denied,
    StillConnected,
    Review,
}

impl McpSignIn {
    fn detail(self, name: &str, size: ControlSize, window: &Window, cx: &App) -> Detail {
        let control = match self {
            Self::Starting => return Detail::Beside("Starting sign-in…".into(), Tone::Plain),
            Self::Finishing => return Detail::Beside("Finishing sign-in…".into(), Tone::Plain),
            Self::Waiting => mcp_sign_in::reopen("accounts.google.com", size, window, cx, |_| {}),
            Self::Editing => mcp_sign_in::reopen("accounts.eu-west-1.identity.example.com", size, window, cx, |_| {}),
            Self::Expired | Self::ExpiredDraft => mcp_sign_in::retry(name, size, window, cx).into_any_element(),
            Self::StillConnected | Self::Review | Self::Rejected | Self::Denied => {
                let label = if matches!(self, Self::StillConnected) {
                    "Signed in"
                } else if matches!(self, Self::Denied) {
                    "Sign-in failed"
                } else {
                    "Review settings"
                };
                let details = mcp_sign_in::details(name, window, cx);
                return Detail::Control(mcp_sign_in::with_warning(label, size, details, window, cx));
            }
        };
        Detail::Control(control)
    }
}

pub fn sign_in_rows(stage: McpSignIn, width: u16) -> Undecided {
    Undecided::new(move |window, cx| {
        let columns = (width >= 640).then(|| Columns::balanced(px(f32::from(width)), px(200.0), window));
        let size = if columns.is_some() { ControlSize::Regular } else { ControlSize::Small };
        let headings = account_row::headings(["Server", "Host", "Authentication"], columns, false, window, cx);
        let target = if matches!(stage, McpSignIn::Editing) {
            ("Runbooks", "https://docs.eu.example.com/mcp")
        } else {
            ("Drive", "https://drivemcp.googleapis.com/mcp/v1")
        };
        let mut rows = vec![
            ("Linear", "https://mcp.linear.app/mcp", Detail::Beside("Signed in".into(), Tone::Plain)),
            (target.0, target.1, stage.detail(target.0, size, window, cx)),
        ];
        if !matches!(stage, McpSignIn::Editing) {
            rows.push(("Sentry", "https://mcp.sentry.dev/mcp", Detail::Beside("Key".into(), Tone::Plain)));
        }
        let mut table = v_flex().line_over(cx);
        for (name, url, detail) in rows {
            let url = ToolServerUrl::stored(url.to_owned());
            let mark = ToolServerIcon::Saved(&url).draw(name, &Arc::default(), window, cx);
            let row = Row {
                id: name.into(),
                name: name.to_owned(),
                picture: Picture::Artwork(Box::new(mark)),
                dim: false,
                marker: (name == target.0
                    && matches!(
                        stage,
                        McpSignIn::Waiting
                            | McpSignIn::Finishing
                            | McpSignIn::ExpiredDraft
                            | McpSignIn::Rejected
                            | McpSignIn::Denied
                    ))
                .then_some(account_row::Marker::Draft),
                how: Some(url.host().to_string().into()),
                detail: Some(detail),
                menu: Some(account_row::menu(format!("{name}-more").into(), name, false, |menu, _, _| menu)),
                card: None,
                under: Vec::new(),
            };
            table = table.child(account_row::record(row, columns, false, window, cx));
        }
        let colors = look::colors(cx);
        v_flex()
            .w(px(f32::from(width)))
            .bg(colors.pane)
            .text_color(colors.text)
            .typeset(Type::Body, window)
            .children(headings)
            .child(table)
            .into_any_element()
    })
}

type Populate = Box<dyn Fn(Menu, &mut Window, &mut App) -> Menu>;
type ShowMenu = fn(&mut Window, &mut App, Populate) -> AnyView;

pub fn approval_menu(host: Option<&'static str>, setup: Option<Setup>, show: ShowMenu) -> Undecided {
    Undecided::new(move |window, cx| {
        let menu = show(
            window,
            cx,
            Box::new(move |menu, _, _| {
                let menu = mcp_sign_in::pending_menu(menu, host, setup.is_some(), |_, _| {});
                match setup {
                    Some(setup) => menu.row(mcp_sign_in::discard(setup, |_, _| {})),
                    None => menu,
                }
            }),
        );
        h_flex().text_color(look::colors(cx).text).typeset(Type::Body, window).child(menu).into_any_element()
    })
}

type ShowTip = fn(&'static str, Option<&'static str>, &mut Window, &mut App) -> AnyView;

pub fn approval_host(show: ShowTip) -> Undecided {
    Undecided::new(move |window, cx| {
        let words = "Reopen approval at accounts.eu-west-1.identity.example.com";
        let tip = show(words, None, window, cx);
        v_flex().items_end().child(sign_in_rows(McpSignIn::Editing, 746)).child(tip).into_any_element()
    })
}

#[derive(Clone, Copy)]
pub enum McpIssue {
    Account,
    Client,
    ExpiredEdit,
    Permissions,
    Denied,
    Provider,
    RejectedClient,
}

pub fn sign_in_problem(issue: McpIssue) -> Undecided {
    Undecided::new(move |_, _| {
        let (reason, advice, setup, action) = match issue {
            McpIssue::Account => {
                ("New sign-in timed out", "Drive is still using the previous account.".to_owned(), None, Action::Retry)
            }
            McpIssue::Client => (
                "Review OAuth settings",
                "Check the client and permissions before signing in again.".to_owned(),
                None,
                Action::Review,
            ),
            McpIssue::ExpiredEdit => (
                "Changes weren’t saved",
                "Sign-in timed out. Drive still uses its previous settings.".to_owned(),
                Some(Setup::Edit),
                Action::Retry,
            ),
            McpIssue::RejectedClient => (
                "Review OAuth settings",
                client_core::mcp_oauth::REJECTED_CLIENT.to_owned(),
                Some(Setup::Add),
                Action::Review,
            ),
            McpIssue::Permissions => {
                ("Check permissions", refusal("invalid_scope"), Some(Setup::Add), Action::Permissions)
            }
            McpIssue::Denied => ("Sign-in failed", refusal("access_denied"), Some(Setup::Add), Action::Retry),
            McpIssue::Provider => ("Sign-in failed", refusal("admin_policy_enforced"), Some(Setup::Add), Action::Retry),
        };
        mcp_sign_in::recovery(reason, advice, mcp_sign_in::dismiss(setup), action.button()).into_any_element()
    })
}

fn refusal(code: &str) -> String {
    let Some(code) = protocol::client::mcp_oauth::OAuthErrorCode::parse(code) else { unreachable!() };
    client_core::mcp_oauth::refusal(&super::OAuthExample::Drive.draft(), &code)
}
