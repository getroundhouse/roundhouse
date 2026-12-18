use client_core::tool_server_edits::Does;
use client_ui::mcp_catalog::{Approval, progress};
use client_ui::mcp_oauth::problem;
use gpui_kit::App;
use look::{ButtonKind, ControlSize};

use super::Drawing;
use super::kept::Kept;
use crate::tool_sign_in::{SignInTo, Stands, UnderWay};

pub(super) fn sign_in(drawing: &Drawing<'_>, under_way: &UnderWay, cx: &App) -> look::Banner {
    let to = under_way.to();
    let project = &drawing.project.name;
    let (name, host) = (to.name(), to.host());
    let back_to_setup = under_way.setup().is_some();
    let cancel = || drawing.act(Kept::put_away_sign_in);
    let close = || {
        let cancel = cancel();
        look::button("mcp-close", ButtonKind::Quiet, ControlSize::Small, "Close")
            .on_click(move |_, window, cx| cancel(window, cx))
    };
    match under_way.stands() {
        Stands::Starting(_) => {
            progress(format!("Asking {host} how to sign in to {name} for {project}."), back_to_setup, cancel())
        }
        Stands::Waiting(waiting) => {
            let action = match to {
                SignInTo::New(_) => Does::Add,
                SignInTo::Again { .. } => Does::SignIn,
                SignInTo::Edited(_) => Does::Save,
            };
            let approval = Approval { project, name: &name, host: &host, page: waiting.host(), action, back_to_setup };
            approval.banner(cancel(), drawing.act(Kept::open_sign_in_page))
        }
        Stands::Finishing(_) => {
            progress(format!("Finishing sign-in to {name} for {project}."), back_to_setup, cancel())
        }
        Stands::NoWay(no_page) => problem("mcp-panel-says", no_page.why().to_owned()).answer(close()),
        Stands::Failed(why) => {
            let retry = drawing.act(Kept::try_sign_in_again);
            problem("mcp-refused", why.clone()).answer(close()).answer(
                look::button("mcp-try-again", ButtonKind::Borderless, ControlSize::Small, "Try again")
                    .off(!drawing.can_ask(cx))
                    .on_click(move |_, window, cx| retry(window, cx)),
            )
        }
    }
}
