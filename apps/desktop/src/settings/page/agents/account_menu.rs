use gpui_kit::{AnyElement, App, SharedString, Window};
use protocol::model::{Account, AgentKind};

use super::super::account_row;
use super::Drawing;
use super::kept::To;

pub(super) fn menu(drawing: &Drawing<'_>, account: &Account, agent: AgentKind, called: &str, cx: &App) -> AnyElement {
    let description = drawing.agents.of(agent);
    let can_connect = description.is_some_and(protocol::model::AgentDescription::accepts_login);
    let sign_in = description.and_then(|agent| agent.sign_in);
    let off = !drawing.kept.read(cx).can_ask();
    let (kept, account, name) = (drawing.kept.clone(), account.clone(), called.to_string());
    let id = SharedString::from(format!("account-more-{}", account.id));
    account_row::menu(id, called, off, move |menu: look::Menu, _, _| {
        let open = {
            let (kept, account, name) = (kept.clone(), account.clone(), name.clone());
            move |window: &mut Window, cx: &mut App| {
                let to = To::Account { id: account.id.clone(), name: name.clone(), held: account.held_login.is_some() };
                kept.update(cx, |kept, cx| kept.open(agent, sign_in, to, window, cx));
            }
        };
        let connect = if account.held_login.is_some() { "Renew" } else { "Connect again" };
        let reserve = {
            let (kept, account) = (kept.clone(), account.clone());
            look::menu_row("Reserve usage…").on_choose(move |_, cx| {
                kept.update(cx, |kept, cx| kept.open_reserving(&account, cx));
            })
        };
        let menu = if sign_in.is_none() { menu.row(reserve).separator() } else { menu };
        let menu = menu.row(look::menu_row(connect).off(!can_connect).on_choose(move |window, cx| open(window, cx)));
        if account.held_login.is_none() {
            return menu;
        }
        let (kept, id, name) = (kept.clone(), account.id.clone(), name.clone());
        menu.row(look::menu_row("Disconnect").on_choose(move |window, cx| {
            kept.update(cx, |kept, cx| kept.ask_to_disconnect(id.clone(), &name, sign_in, window, cx));
        }))
    })
}
