use client_ui::StatusBox;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{IconName, v_flex};
use gpui_kit::{Anchor, AnyElement, App, Div, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div};
use protocol::client::github_accounts::GithubLoginPreview;
use protocol::model::{GithubAccount, GithubAccountId, SentCredential};

use super::super::account_row::{self, Detail, Picture, Row, Tone};
use super::super::lists::{list as rows_of, said_in_the_list};
use super::super::{layout, rows};
use super::kept::{Asked, Kept, Panel, Shows};
use super::words::{self, Standing};
use super::{Drawing, account_menu, app_panel_drawn, app_rows, connect_panels, sign_in_panel};

pub(super) fn list(drawing: &Drawing<'_>, window: &Window, cx: &App) -> Div {
    let kept = drawing.kept.read(cx);
    let opening = drawing.kept.clone();
    let connect = look::button("git-connect", look::ButtonKind::Main, look::ControlSize::Regular, "Connect account")
        .icon(IconName::Plus)
        .off(!drawing.can_ask(cx) || kept.panel.is_some())
        .on_click(move |_, _, cx| opening.update(cx, Kept::open_choosing));
    let panel = kept.panel.as_ref().map(|panel| draw_panel(drawing, panel, window, cx));
    let accounts = listed(drawing.records.github_accounts(), drawing.github.and_then(|github| github.account.as_ref()));
    let said = accounts.is_empty().then(|| said_in_the_list("git-none-added", words::none_added().into(), window, cx));
    let rows = accounts.iter().map(|account| account_row(drawing, account, window, cx));
    let blocked = blocked(drawing, !accounts.is_empty(), window, cx);
    let headings = account_row::headings(
        ["Account", "Connection", "Status"],
        drawing.layout.columns,
        accounts.is_empty(),
        window,
        cx,
    );
    let entries = rows_of(cx).children(said).children(rows).children(app_rows::not_installed(drawing, window, cx));
    let list = v_flex().children(headings).child(entries);
    let header = v_flex()
        .gap(look::Space::Small)
        .child(layout::header("Git", connect, window))
        .child(default_account(drawing, &accounts, window, cx))
        .children(blocked);
    layout::page(layout::RECORDS).child(header).child(drawing.layout.show(list, panel, cx))
}

fn default_account(drawing: &Drawing<'_>, accounts: &[&GithubAccount], window: &Window, cx: &App) -> Div {
    let choices: Vec<_> = accounts
        .iter()
        .map(|account| {
            (
                account.id.clone(),
                drawing.records.github_username(account).to_string(),
                account.held_login.as_ref().map_or_else(|| "Disconnected".into(), |h| words::connected_by(h.how)),
                drawing.standing(account, cx).works(),
                drawing.is_default(account),
            )
        })
        .collect();
    let name =
        choices.iter().find(|c| c.4).map_or_else(|| "No default".to_string(), |c| format!("{}  ·  {}", c.1, c.2));
    let kept = drawing.kept.clone();
    let picker = rows::select("git-default", name)
        .off(!drawing.can_ask(cx) || kept.read(cx).choosing.is_some() || !choices.iter().any(|c| c.3))
        .menu(Anchor::TopRight, move |mut menu, _, _| {
            for (id, name, method, works, chosen) in &choices {
                let (kept, id, selected) = (kept.clone(), id.clone(), *chosen);
                menu = menu.row(
                    look::menu_row(name.clone())
                        .note(method.clone(), look::NoteKind::Detail)
                        .chosen(selected)
                        .off(!works)
                        .on_choose(move |_, cx| {
                            if !selected {
                                kept.update(cx, |kept, cx| {
                                    kept.make_default(id.clone(), Vec::new(), cx);
                                });
                            }
                        }),
                );
            }
            menu
        });
    let row = rows::setting("Default account", words::DEFAULT_SAYS, picker, window, cx);
    let Some(account) = drawing.github.and_then(|g| g.account.clone()) else { return row };
    let kept = drawing.kept.clone();
    let state = drawing.kept.read(cx);
    row.children(state.running.action(
        &GithubLoginPreview::Account { account: account.clone() },
        !drawing.can_ask(cx) || state.choosing.is_some(),
        window,
        cx,
        move |ids, cx| {
            kept.update(cx, |kept, cx| kept.make_default(account.clone(), ids, cx));
        },
    ))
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
    let selected = kept.panel.as_ref().and_then(Panel::renewing) == Some(&account.id);
    let (picture, detail, menu) = match &account.installation {
        Some(installed) => app_rows::installation_parts(drawing, account, installed, &standing, tone, cx),
        None => (
            Picture::of(&drawing.records.github_username(account).to_string()),
            standing.said().map(|said| Detail::Said(said, tone)),
            Some(account_menu::menu(drawing, account, cx)),
        ),
    };
    let shown = Row {
        id,
        picture,
        name: drawing.records.github_username(account).to_string(),
        dim: standing == Standing::Disconnected,
        marker: drawing.is_default(account).then_some(account_row::Marker::Default),
        how: account.held_login.map(|held| words::connected_by(held.how)),
        detail,
        menu,
        card: None,
        under: failed.into_iter().collect(),
    };
    account_row::record(shown, drawing.layout.columns, selected, window, cx)
}
