use gpui_kit::{
    App, InteractiveElement as _, ParentElement as _, Role, StatefulInteractiveElement as _, TestSupportExt as _, div,
};
use look::{BannerKind, ButtonKind, ControlSize};

use super::Drawing;
use super::kept::Kept;
use crate::tool_sign_in::{SignInTo, Stands, UnderWay};

pub(super) fn sign_in(drawing: &Drawing<'_>, under_way: &UnderWay, cx: &App) -> look::Banner {
    let (to, stands) = (under_way.to(), under_way.stands());
    let project = &drawing.project.name;
    let (name, host) = (to.name(), to.host());
    let said = match stands {
        Stands::Starting(_) => format!("Asking {host} how to sign in to {name} for {project}."),
        Stands::Waiting(waiting) => {
            let action = match to {
                SignInTo::New(_) => "adding it to",
                SignInTo::Again { .. } => "signing in for",
                SignInTo::Edited(_) => "saving it for",
            };
            format!("Approve {name} at {} for {host} to finish {action} {project}.", waiting.host())
        }
        Stands::Finishing(_) => format!("Finishing sign-in to {name} for {project}."),
        Stands::NoWay(no_page) => no_page.why().to_owned(),
        Stands::Failed(why) => why.clone(),
    };
    let failed = matches!(stands, Stands::NoWay(_) | Stands::Failed(_));
    let kind = if failed { BannerKind::Error } else { BannerKind::Note };
    let (id, label) = if failed {
        ("mcp-close", "Close")
    } else if under_way.oauth.is_some() && !matches!(to, SignInTo::Again { .. }) {
        ("mcp-cancel", "Back to setup")
    } else {
        ("mcp-cancel", "Cancel")
    };
    let cancel = drawing.act(Kept::put_away_sign_in);
    let message = if matches!(stands, Stands::Failed(_)) { "mcp-refused" } else { "mcp-panel-says" };
    let text = div().id(message).role(Role::Status).aria_label(said.clone()).child(said).test_support();
    let banner = look::banner(kind).child(text).answer(
        look::button(id, ButtonKind::Quiet, ControlSize::Small, label)
            .on_click(move |_, window, cx| cancel(window, cx)),
    );
    match stands {
        Stands::Waiting(_) => {
            let open = drawing.act(Kept::open_sign_in_page);
            banner.answer(
                look::button("mcp-open-page", ButtonKind::Borderless, ControlSize::Small, "Reopen browser")
                    .on_click(move |_, window, cx| open(window, cx)),
            )
        }
        Stands::Failed(_) => {
            let retry = drawing.act(Kept::try_sign_in_again);
            banner.answer(
                look::button("mcp-try-again", ButtonKind::Borderless, ControlSize::Small, "Try again")
                    .off(!drawing.can_ask(cx))
                    .on_click(move |_, window, cx| retry(window, cx)),
            )
        }
        _ => banner,
    }
}
