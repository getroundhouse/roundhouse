use client_ui::StatusBox;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{IconName, v_flex};
use gpui_kit::{AnyElement, App, Div, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div};
use protocol::model::{GithubAccount, GithubAccountId, SentCredential};

use super::super::account_row::{self, Detail, Picture, Row, Tone};
use super::super::lists::{heading, list as rows_of, said_in_the_list};
use super::git_page::COLUMNS;
use super::kept::{Asked, Kept, Panel, Shows};
use super::words::{self, Standing};
use super::{Drawing, account_menu, app_panel_drawn, app_rows, connect_panels, sign_in_panel};

pub(super) fn list(drawing: &Drawing<'_>, window: &Window, cx: &App) -> Div {
    let kept = drawing.kept.read(cx);
    let at_top = kept.panel.as_ref().filter(|panel| panel.under().is_none());
    let opening = drawing.kept.clone();
    let connect =
        look::button("git-connect", look::ButtonKind::Outlined, look::ControlSize::Regular, "Connect account")
            .icon(IconName::Plus)
            .off(!drawing.can_ask(cx) || at_top.is_some())
            .on_click(move |_, _, cx| opening.update(cx, Kept::open_choosing));
    let panel = at_top.map(|panel| div().py(look::Space::Large).child(draw_panel(drawing, panel, window, cx)));
    let accounts = listed(drawing.records.github_accounts(), drawing.github.and_then(|github| github.account.as_ref()));
    let said = (accounts.is_empty() && panel.is_none())
        .then(|| said_in_the_list("git-none-added", words::none_added().into(), window, cx));
    let rows = accounts.iter().map(|account| account_row(drawing, account, window, cx));
    let blocked = blocked(drawing, !accounts.is_empty(), window, cx);
    let list = rows_of(cx).children(panel).children(blocked).children(said).children(rows);
    let list = list.children(app_rows::not_installed(drawing, window, cx));
    v_flex()
        .child(heading("Added", None, words::added_says(), Some(connect.into_any_element()), window, cx))
        .child(list)
}

/// The default first, since it's the one used, then those the hub holds a login for, then the rest.
pub(super) fn listed<'a>(
    mut listed: Vec<&'a GithubAccount>,
    default: Option<&GithubAccountId>,
) -> Vec<&'a GithubAccount> {
    listed.sort_by_key(|account| (Some(&account.id) != default, account.held_login.is_none()));
    listed
}

pub(super) fn draw_panel(drawing: &Drawing<'_>, panel: &Panel, window: &Window, cx: &App) -> AnyElement {
    match &panel.shows {
        Shows::Choosing(choosing) => connect_panels::choosing(drawing, panel, choosing, window, cx),
        Shows::Token(token) => connect_panels::token(drawing, panel, token, window, cx),
        Shows::SignIn(sign_in) => sign_in_panel::sign_in(drawing, panel, sign_in, window, cx),
        Shows::App(app) => app_panel_drawn::app(drawing, panel, app, window, cx),
    }
}

/// Agents can't push until it's put right, rather than push as the machine's login. Said in the hub's words, as the
/// block gives them to git.
fn blocked(drawing: &Drawing<'_>, has_accounts: bool, window: &Window, cx: &App) -> Option<AnyElement> {
    let (lead, reason) = match drawing.sent()? {
        SentCredential::Blocked { reason, .. } => ("Roundhouse can't use its GitHub account.", reason),
        SentCredential::NoAccount { reason } if has_accounts => ("No account is the default.", reason),
        _ => return None,
    };
    let said = StatusBox {
        id: "git-blocked",
        icon: Lucide::TriangleAlert,
        tone: client_ui::Tone::Problem,
        lead: Some(lead.into()),
        detail: reason.clone().into(),
        progress: None,
        action: None,
    };
    Some(div().py(look::Space::Large).child(said.draw(window, cx)).into_any_element())
}

fn account_row(drawing: &Drawing<'_>, account: &GithubAccount, window: &Window, cx: &App) -> AnyElement {
    let standing = drawing.standing(account, cx);
    let tone = match standing {
        Standing::Works { .. } | Standing::Disconnected => Tone::Plain,
        Standing::Renewing | Standing::GhUnread => Tone::Warning,
        Standing::Ended { .. }
        | Standing::SignInAgain
        | Standing::CantBeUsed
        | Standing::GhLoggedOut
        | Standing::GhOtherUser => Tone::Problem,
    };
    let kept = drawing.kept.read(cx);
    let id = SharedString::from(format!("git-account-{}", account.id));
    let failed = kept.failed(&Asked::Account(account.id.clone()));
    let failed = failed.map(|said| account_row::failed_line(&id, said, window, cx));
    let panel = kept.panel.as_ref().filter(|panel| panel.under() == Some(&account.id));
    let panel = panel
        .map(|panel| div().pb(look::Space::Large).child(draw_panel(drawing, panel, window, cx)).into_any_element());
    let (picture, detail, menu) = match &account.installation {
        Some(installed) => app_rows::installation_parts(drawing, account, installed, &standing, tone, cx),
        None => (
            Picture::of(&drawing.records.github_username(account).to_string()),
            standing.said().map(|said| Detail::Said(said, tone)),
            Some(account_menu::menu(drawing, account, standing.works(), cx)),
        ),
    };
    let shown = Row {
        id,
        picture,
        name: drawing.records.github_username(account).to_string(),
        dim: standing == Standing::Disconnected,
        default: drawing.is_default(account),
        how: account.held_login.map(|held| words::connected_by(held.how)),
        detail,
        menu,
        card: None,
        under: failed.into_iter().chain(panel).collect(),
    };
    account_row::row(shown, COLUMNS, window, cx)
}
