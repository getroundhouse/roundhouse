use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    Anchor, AnyElement, App, Div, IntoElement, ParentElement as _, Pixels, SharedString, Styled as _, Window, div, px,
};
use look::{Lined as _, Typeset as _};
use protocol::model::{Account, AccountDefault, AgentDescription};

use super::super::lists::{heading, list};
use super::Drawing;
use super::choosing::Choice;

const AUTOMATIC_SAYS: &str = "Each new chat goes to the account with the most of its week to spare, short of what's \
                              reserved. Chats already on an account stay there.";

/// Room for an account's name and how much of its week is left beside it.
const MENU_WIDTH: Pixels = px(240.0);

const INTRO: &str =
    "Choose which account new chats use across this hub. A chat stays on its account until you move it.";

pub(super) fn section(drawing: &Drawing<'_>, accounts: &[&Account], window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    // Until the hub's settings have arrived, nothing says which account is any kind's default.
    let rows: Vec<Div> = drawing.defaults.map_or_else(Vec::new, |defaults| {
        drawing.agents.with_logins().map(|agent| row(drawing, defaults, agent, accounts, window, cx)).collect()
    });
    let rows = (!rows.is_empty()).then(|| list(cx).children(rows));
    let error = drawing.kept.read(cx).choosing.error.as_ref().map(|said| {
        div().pt(look::Space::Medium).typeset(look::Type::Body, window).text_color(colors.error).child(said.clone())
    });
    v_flex().child(heading("Default accounts", None, INTRO, None, window, cx)).children(rows).children(error)
}

fn row(
    drawing: &Drawing<'_>,
    defaults: &[AccountDefault],
    agent: &AgentDescription,
    accounts: &[&Account],
    window: &Window,
    cx: &App,
) -> Div {
    let selected = defaults.iter().find(|choice| choice.agent == agent.kind);
    let account = selected.and_then(|choice| accounts.iter().find(|account| account.id == choice.account).copied());
    let automatic = selected.is_some_and(|choice| choice.automatic);
    let label = match (selected, account) {
        _ if automatic => "Automatic".to_string(),
        (None, _) => "Machine login".to_string(),
        (Some(_), None) => "Loading account…".to_string(),
        (_, Some(account)) => crate::names::called(drawing.records, account),
    };
    // Automatic leaves out an account whose login can't be used, so that one blocks nothing.
    let blocked = !automatic && account.is_some_and(|account| !account.works_for(agent.kind, drawing.now_ms));
    let says = match (selected, account) {
        _ if automatic => Some(AUTOMATIC_SAYS),
        _ if blocked => Some(
            "Renew or reconnect it. Until then, chats on it can't start, nor can new chats unless you choose another.",
        ),
        (None, _) => Some("Used only while no default account has been added."),
        (Some(_), Some(_)) => Some("Chats already on another account stay there."),
        (Some(_), None) => None,
    };
    let colors = look::colors(cx);
    let says = says.map(|says| {
        div()
            .typeset(look::Type::Body, window)
            .text_color(if blocked { colors.error } else { colors.text_muted })
            .child(says)
    });
    let description = v_flex().flex_1().min_w_0().gap(look::Space::XSmall).child(agent.name.clone()).children(says);
    h_flex()
        .gap(look::Space::XLarge)
        .py(look::Space::Medium)
        .line_under(cx)
        .child(description)
        .child(picker(drawing, selected, agent, accounts, label, cx))
}

fn picker(
    drawing: &Drawing<'_>,
    selected: Option<&AccountDefault>,
    agent: &AgentDescription,
    accounts: &[&Account],
    label: String,
    cx: &App,
) -> AnyElement {
    let choices: Vec<_> = accounts
        .iter()
        .filter(|account| account.works_for(agent.kind, drawing.now_ms))
        .map(|account| {
            let week = crate::limits::week_left(drawing.records, account, drawing.now_ms);
            (account.id.clone(), crate::names::called(drawing.records, account), week)
        })
        .collect();
    let kept = drawing.kept.read(cx);
    let disabled = !kept.can_ask() || kept.choosing.pending.is_some() || choices.is_empty();
    let kept = drawing.kept.clone();
    let kind = agent.kind;
    let can_choose_automatically = agent.login.is_some();
    let selected = selected
        .map(|choice| if choice.automatic { Choice::Automatic } else { Choice::Account(choice.account.clone()) });
    look::button(
        SharedString::from(format!("account-default-{}", kind.as_str())),
        look::ButtonKind::Outlined,
        look::ControlSize::Regular,
        label,
    )
    .width(px(200.0))
    .off(disabled)
    .menu(Anchor::TopRight, move |menu: look::Menu, _, _| {
        let choose = |choice: Choice| {
            let kept = kept.clone();
            move |_: &mut Window, cx: &mut App| {
                kept.update(cx, |kept, cx| kept.choose_default(kind, choice.clone(), cx));
            }
        };
        let automatic = look::menu_row("Automatic").note("Most to spare", look::NoteKind::Detail);
        let automatic = automatic.chosen(selected == Some(Choice::Automatic)).on_choose(choose(Choice::Automatic));
        let menu = menu.width(MENU_WIDTH);
        let menu = if can_choose_automatically { menu.row(automatic).separator() } else { menu };
        choices.iter().fold(menu, |menu, (account, name, week)| {
            let choice = Choice::Account(account.clone());
            let row = look::menu_row(name.clone()).chosen(selected.as_ref() == Some(&choice));
            let row = match week {
                Some(week) => row.note(week.clone(), look::NoteKind::Detail),
                None => row,
            };
            menu.row(row.on_choose(choose(choice)))
        })
    })
    .into_any_element()
}
