//! Sign in again and Edit are off while a panel is open, since either opens a panel in its place, so nothing typed in
//! one goes.

use gpui_kit::{AnyElement, App, Context, SharedString, Window};
use protocol::model::{ToolServer, ToolServerAuth};

use super::super::account_row;
use super::Drawing;
use super::kept::Kept;

type Act = fn(&mut Kept, &ToolServer, &mut Window, &mut Context<Kept>);

pub(super) fn menu(drawing: &Drawing<'_>, server: &ToolServer, cx: &App) -> AnyElement {
    let (kept, server) = (drawing.kept.clone(), server.clone());
    let id = SharedString::from(format!("mcp-more-{}", server.id));
    let name = server.name.clone();
    let panel_open = drawing.kept.read(cx).panel.is_some();
    account_row::menu(id, name.as_str(), !drawing.can_ask(cx), move |menu: look::Menu, _, _| {
        let item = |label: &'static str, act: Act| {
            let (kept, server) = (kept.clone(), server.clone());
            look::menu_row(label)
                .on_choose(move |window, cx| kept.update(cx, |kept, cx| act(kept, &server, window, cx)))
        };
        let menu = match server.auth {
            ToolServerAuth::SignIn { .. } => menu.row(item("Sign in again", Kept::sign_in_again).off(panel_open)),
            ToolServerAuth::Key { .. } | ToolServerAuth::Neither | ToolServerAuth::Unknown => menu,
        };
        let menu = match server.auth {
            ToolServerAuth::SignIn { .. } | ToolServerAuth::Key { .. } | ToolServerAuth::Neither => {
                menu.row(item("Edit", Kept::open_edit).off(panel_open)).separator()
            }
            ToolServerAuth::Unknown => menu,
        };
        menu.row(item("Remove", Kept::ask_to_remove).removes())
    })
}
